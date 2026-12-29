//! Continuous effect and layer system.
//!
//! MTG uses a layer system (rule 613) to determine how continuous effects
//! interact. Effects are applied in layer order, and within a layer by timestamp.

use crate::filter::ObjectFilterExt as _;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::FxMap;
use crate::ability::{
    Ability, AbilityKind, ActivatedAbilityRuntimeExt as _, extract_static_abilities,
};
use crate::color::{Color, ColorSet};
use crate::effect::{Until, Value};
use crate::filter::{ComparisonRuntimeExt, LayeredSubject, PlayerFilterExt};
use crate::game_state::ObjectMap;
use crate::ids::{ObjectId, PlayerId};
use crate::mana::ManaCost;
use crate::object::{CounterType, Object, SharedStr, SharedVec};
use crate::object_query::candidate_ids_for_filter;
use crate::snapshot::{CopiableValues, ObjectSnapshot};
use crate::static_abilities::{StaticAbility, StaticAbilityId};
use crate::tag::{SOURCE_EXILED_TAG, TagKey};
use crate::target::{ChooseSpec, ObjectFilter, PlayerFilter, SourceReferenceSurface};
use crate::types::{CardType, Subtype, SubtypeFamily, Supertype};
use crate::zone::Zone;

mod ability_origins;
pub use ability_origins::{
    AbilityEffectOrigin, AbilityOrigin, CalculatedAbilities, ContinuousAbilityOrigin,
};
mod layer_resolution;
pub mod text_changes;
pub(crate) mod optional_text_fragments;
pub(crate) mod text_change_predicates;
pub mod text_change_programs;
pub(crate) mod text_change_modifications;
pub(crate) mod text_change_statics;
pub(crate) mod text_change_triggers;
pub(crate) mod value_context;
use layer_resolution::*;
pub(crate) use layer_resolution::{bind_effect_controller_to_layer_frame, resolve_value_direct};

/// Corrected end turn for an "until the end of your next turn" duration that
/// was predicted as `expires`, evaluated as `turn_number` begins (every
/// affected effect was created during an earlier turn). Returns `None` when
/// the prediction stands. The controller taking this turn makes it their next
/// turn (an extra turn of theirs included); a predicted turn that went to
/// someone else waits for the controller's real next turn. Durations of a
/// departed controller are left alone (CR 800.4m clamps them).
pub(crate) fn next_turn_end_prediction_correction(
    expires: u32,
    controller: PlayerId,
    turn_number: u32,
    active_players: &[PlayerId],
    players_in_game: &[PlayerId],
) -> Option<u32> {
    if !players_in_game.contains(&controller) || expires < turn_number {
        return None;
    }
    if active_players.contains(&controller) {
        (expires > turn_number).then_some(turn_number)
    } else {
        (expires == turn_number).then_some(u32::MAX)
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod cow_snapshot_tests;
#[cfg(test)]
mod text_change_spell_tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DependencySortMode {
    Baseline,
    Heuristic,
}

#[derive(Clone, PartialEq)]
enum EffectApplicabilityCacheTarget {
    AllPermanents,
    AllCreatures,
    Filter(ObjectFilter),
}

struct EffectApplicabilityCacheEntry {
    target: EffectApplicabilityCacheTarget,
    controller: PlayerId,
    affected: Vec<(usize, ObjectId)>,
}

/// The seven layers in which continuous effects are applied.
/// Per MTG rule 613, effects are applied in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    /// Layer 1: Copy effects
    Copy = 1,

    /// Layer 2: Control-changing effects
    Control = 2,

    /// Layer 3: Text-changing effects
    Text = 3,

    /// Layer 4: Type-changing effects
    Type = 4,

    /// Layer 5: Color-changing effects
    Color = 5,

    /// Layer 6: Ability-adding/removing effects
    Ability = 6,

    /// Layer 7: Power/toughness effects (has sublayers)
    PowerToughness = 7,
}

/// Sublayers within Layer 7 (Power/Toughness).
/// Per MTG rule 613.4, these are applied in order.
///
/// IMPORTANT: Per Rule 613.4c, counters that modify power and/or toughness
/// (like +1/+1 and -1/-1) are part of sublayer 7c, NOT a separate sublayer.
/// Counters are applied in timestamp order along with other 7c effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum PtSublayer {
    /// 7a: Characteristic-defining abilities that set P/T
    /// (e.g., Tarmogoyf's "* / *+1")
    CharacteristicDefining = 0,

    /// 7b: Effects that set P/T to specific values
    /// (e.g., "becomes a 3/3 creature")
    Setting = 1,

    /// 7c: Effects that modify P/T (including counters)
    /// Per Rule 613.4c, +1/+1 and -1/-1 counters are applied here
    /// in timestamp order with other modifications like +2/+2 effects.
    Modifying = 2,

    /// 7d: Effects that switch P/T
    /// (e.g., "switch target creature's power and toughness")
    /// Note: This was 7e in older rules but is now 7d per CR 613.4d.
    Switching = 3,
}

impl From<ironsmith_core::CompiledPtSublayer> for PtSublayer {
    fn from(value: ironsmith_core::CompiledPtSublayer) -> Self {
        match value {
            ironsmith_core::CompiledPtSublayer::Setting => Self::Setting,
        }
    }
}

/// Distinguishes how a continuous effect was created, which affects how it applies.
///
/// # MTG Rules Context
///
/// Per Rules 611.2c and 611.3a, this distinction matters for determining
/// whether targets are locked at resolution or evaluated dynamically.
///
/// ## Resolution Effects (Rule 611.2c)
///
/// Effects created by resolving spells or abilities have their targets "locked in"
/// at the time they resolve. Even if a filter is part of the effect, it was evaluated
/// once at resolution time.
///
/// ```text
/// Example: "Target creature gets +2/+2 until end of turn"
/// - Target chosen when spell is cast
/// - Effect applies only to that specific creature
/// - If creature leaves battlefield and returns, effect doesn't reapply
/// ```
///
/// ## Static Ability Effects (Rule 611.3a)
///
/// Effects generated by static abilities on permanents apply dynamically.
/// They continuously check their filter and apply to any matching objects.
///
/// ```text
/// Example: "Creatures you control get +1/+1" (Glorious Anthem)
/// - No targets chosen
/// - Effect applies to all creatures you currently control
/// - New creatures you gain control of immediately get the bonus
/// - Creatures that stop being creatures lose the bonus
/// ```
///
/// ## Edge Cases
///
/// Some spells create effects with filters that apply to "all" of something:
/// ```text
/// "Until end of turn, creatures you control get +1/+1"
/// ```
/// Even though this has a filter, it's a Resolution effect - the "creatures you control"
/// was evaluated at resolution time. A creature that enters later won't get the bonus.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum EffectSourceType {
    /// Effect created by a resolving spell or ability (Rule 611.2c).
    /// Targets are locked at resolution time and don't update.
    /// Example: "Target creature gets +2/+2 until end of turn" from a spell.
    Resolution {
        /// The objects that were targeted when the effect resolved.
        /// This effect only applies to these specific objects.
        locked_targets: Vec<ObjectId>,
    },

    /// Effect generated by a static ability (Rule 611.3a).
    /// Applies dynamically to all objects matching its filter.
    /// Example: "Creatures you control get +1/+1" from an anthem.
    #[default]
    StaticAbility,

    /// Effect from a characteristic-defining ability (Rule 604.3).
    /// These define the object's characteristics and are applied in layer 7a.
    /// Example: Tarmogoyf's "* / *+1" power/toughness.
    CharacteristicDefining,

    /// Effect from combat (first strike, double strike damage multipliers).
    /// These are temporary effects created during combat damage steps.
    Combat,

    /// Effect from a copy effect (Rule 707).
    /// These work like static ability effects but are evaluated during layer 1.
    Copy,
}

/// A continuous effect that modifies game state.
#[derive(Debug, Clone, PartialEq)]
pub struct ContinuousEffect {
    /// Unique identifier for this effect
    pub id: ContinuousEffectId,

    /// Identity assigned by registration, independent of layer timestamp.
    /// Static regenerated descriptors have no registration identity.
    pub registration_id: Option<ContinuousEffectId>,

    /// The source that created this effect
    pub source: ObjectId,

    /// The controller of this effect
    pub controller: PlayerId,

    /// Which objects this effect applies to
    pub applies_to: EffectTarget,

    /// The modification this effect makes
    pub modification: Modification,

    /// Static copy programs read this donor in their current layer-1 frame.
    /// None retains the frozen values of ordinary resolved copy effects.
    pub live_copy_source: Option<ObjectId>,

    /// When this effect was created (for timestamp ordering)
    pub timestamp: u64,

    /// Shared identity for multiple layer-parts of one continuous effect.
    ///
    /// CR 613.6 says that once an effect begins to apply in an earlier layer,
    /// later parts of that same effect keep applying to that same object even
    /// if the ability that generated the effect has since been removed.
    pub group: Option<ContinuousEffectGroupId>,

    /// How long this effect lasts
    pub duration: Until,

    /// Turn anchor for turn-based durations such as `Until::YourNextTurn`.
    pub expires_end_of_turn: u32,

    /// Optional condition that must be true for this effect to apply
    pub condition: Option<crate::ConditionExpr>,

    /// How this effect was created - affects target locking behavior.
    /// Per Rule 611.2c, resolution effects lock targets; per 611.3a, static effects don't.
    pub source_type: EffectSourceType,

    /// The originating static ability for effects generated from a static ability.
    ///
    /// This lets dependency resolution detect when another effect would cause
    /// the source to lose the specific static ability that created this effect.
    pub originating_static_ability: Option<StaticAbility>,

    /// Stable generating occurrence; distinct equal abilities are independent.
    pub originating_ability: Option<Box<ContinuousAbilityOrigin>>,

    /// CR 607.1a: a printed ability grants a nested paired ability to itself.
    pub linked_exile_self_grant_owner: Option<Box<crate::linked_exile::LinkedExileOwner>>,
}

/// Unique identifier for a continuous effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ContinuousEffectId(pub u64);

impl ContinuousEffectId {
    pub fn new(id: u64) -> Self {
        Self(id)
    }
}

/// CR 305.7: setting a land's subtype to a basic land type (Blood Moon,
/// Spreading Seas) makes it lose the abilities from its rules text, its old
/// land types and copy effects, but never abilities that other effects grant
/// (Chromatic Lantern). That loss is the ability-layer half of the land-type
/// static, so it applies before every other ability-layer effect and keyword
/// counter, whatever their timestamps.
pub(crate) fn is_land_type_rules_text_ability_loss(effect: &ContinuousEffect) -> bool {
    matches!(
        effect.modification,
        Modification::RemoveLandRulesTextAbilities
    ) || (matches!(effect.modification, Modification::RemoveAllAbilities)
        && effect
            .originating_static_ability
            .as_ref()
            .is_some_and(|ability| {
                ability.id() == crate::static_abilities::StaticAbilityId::SetLandSubtypes
            }))
}

/// Order class of an effect within its layer, applied before timestamps and
/// dependencies: characteristic-defining effects first (CR 613.3), then the
/// CR 305.7 land-type ability loss, then everything else.
pub(crate) fn effect_layer_precedence(effect: &ContinuousEffect) -> u8 {
    if matches!(effect.source_type, EffectSourceType::CharacteristicDefining) {
        0
    } else if is_land_type_rules_text_ability_loss(effect) {
        1
    } else {
        2
    }
}

thread_local! {
    /// Duration predicates may ask for calculated characteristics while those
    /// characteristics are already checking the same effect's duration. The
    /// nested check treats the duration as provisionally active; the outer
    /// check then decides and latches the real result.
    static IN_PROGRESS_DURATION_PREDICATES: RefCell<HashSet<ContinuousEffectId>> =
        RefCell::new(HashSet::new());
    static NESTED_CONTEXT_EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static PREDICATE_CONTEXT_EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn bump_nested_context_epoch() {
    NESTED_CONTEXT_EPOCH.with(|epoch| {
        epoch.set(epoch.get().wrapping_add(1));
    });
}

fn bump_predicate_context_epoch() {
    PREDICATE_CONTEXT_EPOCH.with(|epoch| {
        epoch.set(epoch.get().wrapping_add(1));
    });
    bump_nested_context_epoch();
}

struct DurationPredicateEvaluationGuard(ContinuousEffectId);

impl DurationPredicateEvaluationGuard {
    fn enter(id: ContinuousEffectId) -> Option<Self> {
        // Release the RefCell borrow before constructing the guard: an eager
        // `then_some(Self(..))` builds and immediately drops a guard on the
        // re-entry path, and its Drop re-borrows the same RefCell.
        let inserted =
            IN_PROGRESS_DURATION_PREDICATES.with(|in_progress| in_progress.borrow_mut().insert(id));
        if inserted {
            bump_predicate_context_epoch();
        }
        inserted.then(|| Self(id))
    }
}

impl Drop for DurationPredicateEvaluationGuard {
    fn drop(&mut self) {
        IN_PROGRESS_DURATION_PREDICATES.with(|in_progress| {
            in_progress.borrow_mut().remove(&self.0);
        });
        bump_predicate_context_epoch();
    }
}

/// Shared identifier for the layer-parts of a single continuous effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ContinuousEffectGroupId(pub u64);

impl ContinuousEffectGroupId {
    const STATIC_GROUP_PREFIX: u64 = 1 << 63;
    const STATIC_SOURCE_PREFIX: u64 = 1 << 62;
    const STATIC_SOURCE_ORDINAL_BITS: u64 = 16;
    const STATIC_SOURCE_ID_MASK: u64 = (1 << 46) - 1;

    pub fn runtime(id: u64) -> Self {
        Self(id)
    }

    pub fn static_generated(id: u64) -> Self {
        Self(Self::STATIC_GROUP_PREFIX | id)
    }

    pub fn static_source(source: ObjectId, ordinal: u16) -> Self {
        Self(
            Self::STATIC_SOURCE_PREFIX
                | ((source.0 & Self::STATIC_SOURCE_ID_MASK) << Self::STATIC_SOURCE_ORDINAL_BITS)
                | u64::from(ordinal),
        )
    }
}

/// What objects a continuous effect applies to.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum EffectTarget {
    /// Applies to a specific object
    Specific(ObjectId),

    /// Applies to all objects matching a filter
    Filter(ObjectFilter),

    /// Applies to the source itself
    Source,

    /// Applies to all permanents
    AllPermanents,

    /// Applies to all creatures
    AllCreatures,

    /// Applies to whatever creature the source (equipment/aura) is attached to
    /// Used for equipment grants like "Equipped creature has haste"
    AttachedTo(ObjectId),
}

impl From<crate::target::ChooseSpec> for EffectTarget {
    fn from(_value: crate::target::ChooseSpec) -> Self {
        Self::AllPermanents
    }
}

impl From<ironsmith_core::CompiledContinuousEffectTarget> for EffectTarget {
    fn from(value: ironsmith_core::CompiledContinuousEffectTarget) -> Self {
        match value {
            ironsmith_core::CompiledContinuousEffectTarget::Source => Self::Source,
            ironsmith_core::CompiledContinuousEffectTarget::Filter(filter) => Self::Filter(filter),
        }
    }
}

/// The semantic restriction carried by a registered continuous effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum RestrictionKind {
    CantBeBlocked,
    CantAttack,
    CantBlock,
    DoesntUntap,
}

/// A restriction and its canonical ability occurrence. Calculation clones the
/// payload; it must not register a fresh occurrence on every read.
#[derive(Debug, Clone, PartialEq)]
pub struct RegisteredRestriction {
    kind: RestrictionKind,
    ability: StaticAbility,
}

impl RegisteredRestriction {
    pub fn new(kind: RestrictionKind) -> Self {
        let ability = match kind {
            RestrictionKind::CantBeBlocked => StaticAbility::unblockable(),
            RestrictionKind::CantAttack => StaticAbility::cant_attack(),
            RestrictionKind::CantBlock => StaticAbility::cant_block(),
            RestrictionKind::DoesntUntap => StaticAbility::doesnt_untap(),
        };
        Self { kind, ability }
    }

    pub fn kind(&self) -> RestrictionKind {
        self.kind
    }

    pub fn ability(&self) -> &StaticAbility {
        &self.ability
    }
}

/// Complete restriction payload; the owning codec binds ability occurrences.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct RetainedRestriction<S> {
    pub kind: RestrictionKind,
    pub ability: S,
}

impl<S> RetainedRestriction<S> {
    pub fn try_map_ability<T, Error>(
        self,
        mut map: impl FnMut(S) -> Result<T, Error>,
    ) -> Result<RetainedRestriction<T>, Error> {
        let Self { kind, ability } = self;
        Ok(RetainedRestriction {
            kind,
            ability: map(ability)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestrictionAbilityMismatch {
    pub detail: &'static str,
    pub expected: StaticAbilityId,
    pub actual: StaticAbilityId,
}

impl std::fmt::Display for RestrictionAbilityMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "restriction requires {:?}, found {:?}: {}",
            self.expected, self.actual, self.detail
        )
    }
}
impl std::error::Error for RestrictionAbilityMismatch {}

impl From<RegisteredRestriction> for RetainedRestriction<StaticAbility> {
    fn from(value: RegisteredRestriction) -> Self {
        let RegisteredRestriction { kind, ability } = value;
        Self { kind, ability }
    }
}

impl TryFrom<RetainedRestriction<StaticAbility>> for RegisteredRestriction {
    type Error = RestrictionAbilityMismatch;
    fn try_from(value: RetainedRestriction<StaticAbility>) -> Result<Self, Self::Error> {
        let RetainedRestriction { kind, ability } = value;
        let expected = match kind {
            RestrictionKind::CantBeBlocked => StaticAbilityId::Unblockable,
            RestrictionKind::CantAttack => StaticAbilityId::CantAttack,
            RestrictionKind::CantBlock => StaticAbilityId::CantBlock,
            RestrictionKind::DoesntUntap => StaticAbilityId::DoesntUntap,
        };
        if ability.id() != expected {
            return Err(RestrictionAbilityMismatch {
                expected,
                actual: ability.id(),
                detail: "wrong ability kind",
            });
        }
        if !ability.compiled_model().is_some_and(|model| {
            model.id == Some(expected)
                && matches!(&model.payload, ironsmith_core::StaticAbilityPayload::None)
        }) {
            return Err(RestrictionAbilityMismatch {
                expected,
                actual: ability.id(),
                detail: "expected canonical unit restriction model",
            });
        }
        Ok(Self { kind, ability })
    }
}
/// Runtime specialization of the complete modification schema. Wire codecs
/// specialize the same enum with lossless payload models; no variant is omitted.
pub type Modification = ContinuousModification<
    StaticAbility,
    Ability,
    CopiableValues,
    TextBoxOverlay,
    RegisteredRestriction,
    crate::object::AuraAttachmentMetadata,
>;

/// The modification a continuous effect makes.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum ContinuousModification<S, A, C, T, R, H> {
    // === Layer 1: Copy ===
    /// Become a copy of another object
    CopyOf {
        #[cfg_attr(feature = "serialization", serde(default))]
        retain_original_name: bool,
        /// Copy exception retaining the recipient's card types, supertypes
        /// and subtypes at the point this layer-1 effect applies.
        #[cfg_attr(feature = "serialization", serde(default))]
        retain_original_types: bool,
        target_id: ObjectId,
        /// Copiable values are determined once, when the copy effect begins.
        /// Later changes to the source do not change the copy (CR 707.2).
        copiable_values: Box<C>,
        preserve_source_abilities: bool,
        name_override: Option<String>,
        name_override_surface: Option<SourceReferenceSurface>,
        add_supertypes: Vec<Supertype>,
    },

    // === Layer 2: Control ===
    /// Change controller to a specific player
    ChangeController(PlayerId),
    /// Assign control to the controller in this effect's application context.
    /// Unlike a literal player assignment, retain the relative value until
    /// application so source-controller binding can be evaluated in its layer.
    ChangeControllerToEffectController,

    // === Layer 3: Text ===
    /// Change text (e.g., "Swamp" becomes "Forest")
    ChangeText { from: String, to: String },
    /// Replace an object's text box and the rules-text-derived abilities that go with it.
    SetTextBox(T),
    /// Delete selected optional source groups in layer3; this is not copiable.
    RemoveOptionalTextFragments(u64),
    /// Set a permanent's name.
    SetName(String),
    /// A name sticker inserts words at the remembered position in layer 3.
    InsertNameWords {
        words: String,
        after_word_count: usize,
    },

    // === Layer 4: Type ===
    /// Add card types
    AddCardTypes(Vec<CardType>),

    /// Remove card types
    RemoveCardTypes(Vec<CardType>),

    /// Set card types (replacing existing)
    SetCardTypes(Vec<CardType>),

    /// Add subtypes
    AddSubtypes(Vec<Subtype>),

    /// Add every subtype from a specific subtype family
    AddAllSubtypesOfFamily(SubtypeFamily),

    /// Remove subtypes
    RemoveSubtypes(Vec<Subtype>),

    /// Remove every subtype from a specific subtype family
    RemoveAllSubtypesOfFamily(SubtypeFamily),

    /// Set subtypes (replacing existing)
    SetSubtypes(Vec<Subtype>),

    /// Set an Aura attachment restriction for legality checks.
    SetAuraAttachmentFilter(H),

    /// Add supertypes
    AddSupertypes(Vec<Supertype>),

    /// Remove supertypes
    RemoveSupertypes(Vec<Supertype>),

    /// Remove all creature types
    RemoveAllCreatureTypes,

    // === Layer 5: Color ===
    /// Add colors
    AddColors(ColorSet),

    /// Remove colors
    RemoveColors(ColorSet),

    /// Set colors (replacing existing)
    SetColors(ColorSet),

    /// Make colorless
    MakeColorless,

    // === Layer 6: Ability ===
    /// Add an ability
    AddAbility(S),

    /// Add an ability without creating dependency edges against RemoveAllAbilities.
    /// Used for cards like Bello where Gatherer rulings specify timestamp ordering.

    /// Add a generic ability (activated, triggered, static, or mana).
    AddAbilityGeneric(A),

    /// Replace all abilities with a specific set.
    ///
    /// This is used for effects that explicitly remove all abilities and then
    /// grant a defined set (e.g., basic land type effects that leave only the
    /// corresponding mana ability).
    SetAbilities(Vec<A>),

    /// Copy activated abilities from objects matching a filter.
    CopyActivatedAbilities {
        filter: ObjectFilter,
        #[cfg_attr(feature = "serialization", serde(default))]
        excluded_ability_designations: Vec<String>,
        counter: Option<crate::object::CounterType>,
        include_mana: bool,
        only_loyalty: bool,
        exclude_source_name: bool,
        exclude_source_id: bool,
        force_once_each_turn: bool,
        /// "... except for loyalty abilities" (Scheming Fence).
        #[cfg_attr(feature = "serialization", serde(default))]
        exclude_loyalty: bool,
    },

    /// Copy selected complete static-ability instances from matching objects.
    CopyStaticAbilityVariants {
        filter: ObjectFilter,
        #[cfg_attr(feature = "serialization", serde(default))]
        excluded_ability_designations: Vec<String>,
        #[cfg_attr(feature = "serialization", serde(default))]
        copy_all: bool,
        selectors: Vec<ironsmith_core::StaticAbilityVariantSelector>,
        exclude_source_id: bool,
    },

    /// Copy triggered abilities from objects matching a filter.
    CopyTriggeredAbilities {
        filter: ObjectFilter,
        #[cfg_attr(feature = "serialization", serde(default))]
        excluded_ability_designations: Vec<String>,
        exclude_source_name: bool,
        exclude_source_id: bool,
    },

    /// Add "Whenever this creature deals combat damage to a player, draw a card."
    /// Used by Bello, Bard of the Brambles.
    AddCombatDamageDrawAbility,

    /// Remove an ability
    RemoveAbility(S),

    /// Remove a specific object ability, optionally prohibiting later grants
    /// of the same ability while this continuous effect applies.
    RemoveAbilityGeneric {
        ability: A,
        mode: ironsmith_core::AbilityLossMode,
    },

    /// Remove every static ability of one family ("loses all landwalk
    /// abilities").
    RemoveStaticAbilityFamily(crate::static_abilities::StaticAbilityId),

    /// Remove all abilities
    RemoveAllAbilities,

    /// Remove all non-mana abilities
    RemoveAllAbilitiesExceptMana,

    /// Apply a registered restriction without regenerating its ability identity.
    Restriction(R),

    // === Layer 7: Power/Toughness ===
    /// Set power (7a or 7b depending on source)
    SetPower { value: Value, sublayer: PtSublayer },

    /// Set toughness (7a or 7b depending on source)
    SetToughness { value: Value, sublayer: PtSublayer },

    /// Set both power and toughness
    SetPowerToughness {
        power: Value,
        toughness: Value,
        sublayer: PtSublayer,
    },

    /// Modify power (7c)
    ModifyPower(i32),

    /// Modify toughness (7c)
    ModifyToughness(i32),

    /// Modify both power and toughness (7c) - e.g., +2/+2
    ModifyPowerToughness { power: i32, toughness: i32 },

    /// Modify both power and toughness by values evaluated in the layer system (7c).
    ModifyPowerToughnessValue { power: Value, toughness: Value },

    /// Modify P/T by the affected object's current color count in layer 7c.
    ModifyPowerToughnessByColorCount {
        power_multiplier: i32,
        toughness_multiplier: i32,
    },

    /// Switch power and toughness (7e)
    SwitchPowerToughness,

    /// CR305.7 rules-text/copy ability loss caused by setting basic land types.
    /// Other continuous grants survive; appended for serialized ordinal stability.
    RemoveLandRulesTextAbilities,

    /// CR 612.2 replacement of authored color/type words in layer 3.
    /// Appended to preserve the existing serialized variant ordinals.
    RewriteText(ironsmith_core::TextChange),
    /// A physical merge participates in layer 1a at the merge timestamp.
    MergeComponent { component: crate::ids::StableId, on_top: bool },
    /// Count the affected object's creature types after layer 4 (CR 613.1d).
    ModifyPowerToughnessByCreatureTypes { power: TypeCountScale, toughness: TypeCountScale },
    /// Set the creature subtypes from another object, retaining any specified types (CR 613.1d).
    SetCreatureTypesFrom { donor: ObjectId, retained: Vec<Subtype> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize, serde::Deserialize))]
pub struct TypeCountScale {
    pub multiplier: i32,
    pub maximum: Option<i32>,
}

impl TypeCountScale {
    pub(crate) fn delta(self, count: usize) -> i128 {
        let value = i128::from(self.multiplier) * count as i128;
        self.maximum.map_or(value, |limit| value.min(i128::from(limit)))
    }
}

pub(crate) fn creature_type_count(subtypes: &[Subtype]) -> usize {
    subtypes.iter().filter(|ty| ty.is_creature_type()).copied()
        .collect::<std::collections::HashSet<_>>().len()
}

impl<S, A, C, T, R, H> ContinuousModification<S, A, C, T, R, H> {
    /// Convert every trait-bearing payload without rebuilding the scalar fields.
    /// Copy/text/attachment and restriction models must include their retained
    /// abilities and occurrence identities, not just their display projections.
    /// An unsupported payload returns its converter's error; it is never dropped.
    pub fn try_map_payloads<S2, A2, C2, T2, R2, H2, Error>(
        self,
        mut static_ability: impl FnMut(S) -> Result<S2, Error>,
        mut ability: impl FnMut(A) -> Result<A2, Error>,
        mut copy: impl FnMut(C) -> Result<C2, Error>,
        mut text: impl FnMut(T) -> Result<T2, Error>,
        mut restriction: impl FnMut(R) -> Result<R2, Error>,
        mut attachment: impl FnMut(H) -> Result<H2, Error>,
    ) -> Result<ContinuousModification<S2, A2, C2, T2, R2, H2>, Error> {
        Ok(match self {
            Self::CopyOf {
retain_original_types,
                target_id,
                copiable_values,
                preserve_source_abilities,
                retain_original_name,
                name_override,
                name_override_surface,
                add_supertypes,
            } => ContinuousModification::CopyOf {
retain_original_types,
                target_id,
                copiable_values: Box::new(copy(*copiable_values)?),
                preserve_source_abilities,
                retain_original_name,
                name_override,
                name_override_surface,
                add_supertypes,
            },
            Self::MergeComponent { component, on_top } => ContinuousModification::MergeComponent { component, on_top },
            Self::ChangeController(value) => ContinuousModification::ChangeController(value),
            Self::ChangeControllerToEffectController => {
                ContinuousModification::ChangeControllerToEffectController
            }
            Self::ChangeText { from, to } => ContinuousModification::ChangeText { from, to },
            Self::RewriteText(change) => ContinuousModification::RewriteText(change),
            Self::SetTextBox(value) => ContinuousModification::SetTextBox(text(value)?),
            Self::RemoveOptionalTextFragments(mask) => ContinuousModification::RemoveOptionalTextFragments(mask),
            Self::SetName(value) => ContinuousModification::SetName(value),
            Self::InsertNameWords {
                words,
                after_word_count,
            } => ContinuousModification::InsertNameWords {
                words,
                after_word_count,
            },
            Self::AddCardTypes(value) => ContinuousModification::AddCardTypes(value),
            Self::RemoveCardTypes(value) => ContinuousModification::RemoveCardTypes(value),
            Self::SetCardTypes(value) => ContinuousModification::SetCardTypes(value),
            Self::SetCreatureTypesFrom { donor, retained } => ContinuousModification::SetCreatureTypesFrom { donor, retained },
            Self::AddSubtypes(value) => ContinuousModification::AddSubtypes(value),
            Self::AddAllSubtypesOfFamily(value) => {
                ContinuousModification::AddAllSubtypesOfFamily(value)
            }
            Self::RemoveSubtypes(value) => ContinuousModification::RemoveSubtypes(value),
            Self::RemoveAllSubtypesOfFamily(value) => {
                ContinuousModification::RemoveAllSubtypesOfFamily(value)
            }
            Self::SetSubtypes(value) => ContinuousModification::SetSubtypes(value),
            Self::SetAuraAttachmentFilter(value) => {
                ContinuousModification::SetAuraAttachmentFilter(attachment(value)?)
            }
            Self::AddSupertypes(value) => ContinuousModification::AddSupertypes(value),
            Self::RemoveSupertypes(value) => ContinuousModification::RemoveSupertypes(value),
            Self::RemoveAllCreatureTypes => ContinuousModification::RemoveAllCreatureTypes,
            Self::AddColors(value) => ContinuousModification::AddColors(value),
            Self::RemoveColors(value) => ContinuousModification::RemoveColors(value),
            Self::SetColors(value) => ContinuousModification::SetColors(value),
            Self::MakeColorless => ContinuousModification::MakeColorless,
            Self::AddAbility(value) => ContinuousModification::AddAbility(static_ability(value)?),
            Self::AddAbilityGeneric(value) => {
                ContinuousModification::AddAbilityGeneric(ability(value)?)
            }
            Self::SetAbilities(values) => ContinuousModification::SetAbilities(
                values
                    .into_iter()
                    .map(&mut ability)
                    .collect::<Result<Vec<_>, Error>>()?,
            ),
            Self::CopyActivatedAbilities {
                excluded_ability_designations,
                filter,
                counter,
                include_mana,
                only_loyalty,
                exclude_source_name,
                exclude_source_id,
                force_once_each_turn,
                exclude_loyalty,
            } => ContinuousModification::CopyActivatedAbilities {
                excluded_ability_designations,
                filter,
                counter,
                include_mana,
                only_loyalty,
                exclude_source_name,
                exclude_source_id,
                force_once_each_turn,
                exclude_loyalty,
            },
            Self::CopyStaticAbilityVariants {
                excluded_ability_designations,
                copy_all,
                filter,
                selectors,
                exclude_source_id,
            } => ContinuousModification::CopyStaticAbilityVariants {
                excluded_ability_designations,
                copy_all,
                filter,
                selectors,
                exclude_source_id,
            },
            Self::CopyTriggeredAbilities {
                excluded_ability_designations,
                filter,
                exclude_source_name,
                exclude_source_id,
            } => ContinuousModification::CopyTriggeredAbilities {
                excluded_ability_designations,
                filter,
                exclude_source_name,
                exclude_source_id,
            },
            Self::AddCombatDamageDrawAbility => ContinuousModification::AddCombatDamageDrawAbility,
            Self::RemoveAbility(value) => {
                ContinuousModification::RemoveAbility(static_ability(value)?)
            }
            Self::RemoveAbilityGeneric {
                ability: value,
                mode,
            } => ContinuousModification::RemoveAbilityGeneric {
                ability: ability(value)?,
                mode,
            },
            Self::RemoveStaticAbilityFamily(value) => {
                ContinuousModification::RemoveStaticAbilityFamily(value)
            }
            Self::RemoveAllAbilities => ContinuousModification::RemoveAllAbilities,
            Self::RemoveLandRulesTextAbilities => {
                ContinuousModification::RemoveLandRulesTextAbilities
            }
            Self::RemoveAllAbilitiesExceptMana => {
                ContinuousModification::RemoveAllAbilitiesExceptMana
            }
            Self::Restriction(value) => ContinuousModification::Restriction(restriction(value)?),
            Self::SetPower { value, sublayer } => {
                ContinuousModification::SetPower { value, sublayer }
            }
            Self::SetToughness { value, sublayer } => {
                ContinuousModification::SetToughness { value, sublayer }
            }
            Self::SetPowerToughness {
                power,
                toughness,
                sublayer,
            } => ContinuousModification::SetPowerToughness {
                power,
                toughness,
                sublayer,
            },
            Self::ModifyPower(value) => ContinuousModification::ModifyPower(value),
            Self::ModifyToughness(value) => ContinuousModification::ModifyToughness(value),
            Self::ModifyPowerToughness { power, toughness } => {
                ContinuousModification::ModifyPowerToughness { power, toughness }
            }
            Self::ModifyPowerToughnessValue { power, toughness } => {
                ContinuousModification::ModifyPowerToughnessValue { power, toughness }
            }
            Self::ModifyPowerToughnessByColorCount {
                power_multiplier,
                toughness_multiplier,
            } => ContinuousModification::ModifyPowerToughnessByColorCount {
                power_multiplier,
                toughness_multiplier,
            },
            Self::ModifyPowerToughnessByCreatureTypes { power, toughness } =>
                ContinuousModification::ModifyPowerToughnessByCreatureTypes { power, toughness },
            Self::SwitchPowerToughness => ContinuousModification::SwitchPowerToughness,
        })
    }
}

impl Modification {
    pub fn restriction(kind: RestrictionKind) -> Self {
        Self::Restriction(RegisteredRestriction::new(kind))
    }

    pub fn try_from_model<StaticModel, AbilityModel, Error>(
        modification: ironsmith_core::CompiledContinuousModification<StaticModel, AbilityModel>,
        mut convert_static_ability: impl FnMut(StaticModel) -> Result<StaticAbility, Error>,
        mut convert_ability: impl FnMut(AbilityModel) -> Result<Ability, Error>,
        mut convert_removed_ability: impl FnMut(AbilityModel) -> Result<Ability, Error>,
    ) -> Result<Self, Error> {
        Ok(match modification {
            ironsmith_core::CompiledContinuousModification::AddAbility(ability) => {
                Self::AddAbility(convert_static_ability(ability)?)
            }
            ironsmith_core::CompiledContinuousModification::AddAbilityGeneric(ability) => {
                Self::AddAbilityGeneric(convert_ability(ability)?)
            }
            ironsmith_core::CompiledContinuousModification::RemoveAbility(ability) => {
                Self::RemoveAbilityGeneric {
                    ability: convert_removed_ability(ability)?,
                    mode: ironsmith_core::AbilityLossMode::Lose,
                }
            }
            ironsmith_core::CompiledContinuousModification::RemoveAbilityWithMode { ability, mode } => {
                Self::RemoveAbilityGeneric { ability: convert_removed_ability(ability)?, mode }
            }
            ironsmith_core::CompiledContinuousModification::RemoveStaticAbilityFamily(id) => {
                Self::RemoveStaticAbilityFamily(id)
            }
            ironsmith_core::CompiledContinuousModification::AddCardTypes(card_types) => {
                Self::AddCardTypes(card_types)
            }
            ironsmith_core::CompiledContinuousModification::RemoveCardTypes(card_types) => {
                Self::RemoveCardTypes(card_types)
            }
            ironsmith_core::CompiledContinuousModification::AddSupertypes(supertypes) => {
                Self::AddSupertypes(supertypes)
            }
            ironsmith_core::CompiledContinuousModification::SetName(name) => Self::SetName(name),
            ironsmith_core::CompiledContinuousModification::RemoveSupertypes(supertypes) => {
                Self::RemoveSupertypes(supertypes)
            }
            ironsmith_core::CompiledContinuousModification::SetCardTypes(card_types) => {
                Self::SetCardTypes(card_types)
            }
            ironsmith_core::CompiledContinuousModification::AddSubtypes(subtypes) => {
                Self::AddSubtypes(subtypes)
            }
            ironsmith_core::CompiledContinuousModification::RemoveSubtypes(subtypes) => {
                Self::RemoveSubtypes(subtypes)
            }
            ironsmith_core::CompiledContinuousModification::AddAllSubtypesOfFamily(family) => {
                Self::AddAllSubtypesOfFamily(family)
            }
            ironsmith_core::CompiledContinuousModification::RemoveAllSubtypesOfFamily(family) => {
                Self::RemoveAllSubtypesOfFamily(family)
            }
            ironsmith_core::CompiledContinuousModification::AddColors(colors) => {
                Self::AddColors(colors)
            }
            ironsmith_core::CompiledContinuousModification::SetColors(colors) => {
                Self::SetColors(colors)
            }
            ironsmith_core::CompiledContinuousModification::SetPowerToughness {
                power,
                toughness,
                sublayer,
            } => Self::SetPowerToughness {
                power,
                toughness,
                sublayer: sublayer.into(),
            },
            ironsmith_core::CompiledContinuousModification::SetPower { power, sublayer } => {
                Self::SetPower {
                    value: power,
                    sublayer: sublayer.into(),
                }
            }
            ironsmith_core::CompiledContinuousModification::SetToughness {
                toughness,
                sublayer,
            } => Self::SetToughness {
                value: toughness,
                sublayer: sublayer.into(),
            },
            ironsmith_core::CompiledContinuousModification::DoesntUntap => {
                Self::restriction(RestrictionKind::DoesntUntap)
            }
            ironsmith_core::CompiledContinuousModification::MakeColorless => Self::MakeColorless,
            ironsmith_core::CompiledContinuousModification::RewriteText(change) => Self::RewriteText(change),
            ironsmith_core::CompiledContinuousModification::RemoveAllAbilities => {
                Self::RemoveAllAbilities
            }
            ironsmith_core::CompiledContinuousModification::SwitchPowerToughness => {
                Self::SwitchPowerToughness
            }
        })
    }

    /// Returns which layer this modification applies in.
    pub fn layer(&self) -> Layer {
        match self {
            Modification::CopyOf { .. } | Modification::MergeComponent { .. } => Layer::Copy,

            Modification::ChangeController(_)
            | Modification::ChangeControllerToEffectController => Layer::Control,

            Modification::ChangeText { .. }
            | Modification::RewriteText(_)
            | Modification::SetTextBox(_)
            | Modification::RemoveOptionalTextFragments(_)
            | Modification::SetName(_)
            | Modification::InsertNameWords { .. } => Layer::Text,

            Modification::AddCardTypes(_)
            | Modification::RemoveCardTypes(_)
            | Modification::SetCardTypes(_)
            | Modification::SetCreatureTypesFrom { .. }
            | Modification::AddSubtypes(_)
            | Modification::AddAllSubtypesOfFamily(_)
            | Modification::RemoveSubtypes(_)
            | Modification::RemoveAllSubtypesOfFamily(_)
            | Modification::SetSubtypes(_)
            | Modification::AddSupertypes(_)
            | Modification::RemoveSupertypes(_)
            | Modification::RemoveAllCreatureTypes => Layer::Type,

            Modification::AddColors(_)
            | Modification::RemoveColors(_)
            | Modification::SetColors(_)
            | Modification::MakeColorless => Layer::Color,

            Modification::SetAuraAttachmentFilter(_)
            | Modification::AddAbility(_)
            | Modification::AddAbilityGeneric(_)
            | Modification::SetAbilities(_)
            | Modification::CopyActivatedAbilities { .. }
            | Modification::CopyStaticAbilityVariants { .. }
            | Modification::CopyTriggeredAbilities { .. }
            | Modification::AddCombatDamageDrawAbility
            | Modification::RemoveAbility(_)
            | Modification::RemoveStaticAbilityFamily(_)
            | Modification::RemoveAbilityGeneric { .. }
            | Modification::RemoveAllAbilities
            | Modification::RemoveLandRulesTextAbilities
            | Modification::RemoveAllAbilitiesExceptMana
            | Modification::Restriction(_) => Layer::Ability,

            Modification::SetPower { .. }
            | Modification::SetToughness { .. }
            | Modification::SetPowerToughness { .. }
            | Modification::ModifyPower(_)
            | Modification::ModifyToughness(_)
            | Modification::ModifyPowerToughness { .. }
            | Modification::ModifyPowerToughnessValue { .. }
            | Modification::ModifyPowerToughnessByCreatureTypes { .. }
            | Modification::ModifyPowerToughnessByColorCount { .. }
            | Modification::SwitchPowerToughness => Layer::PowerToughness,
        }
    }

    /// Returns which sublayer this modification applies in (for Layer 7 only).
    /// Bind "the chosen card type/color" in a granted protection or
    /// hexproof-from ability to the choice recorded for `chooser_source`, the
    /// object that grants it (CR 702.16a, 702.11d).
    pub(crate) fn bind_chosen_protection_qualities(
        self,
        game: &crate::game_state::GameState,
        chooser_source: ObjectId,
        static_grant: bool,
    ) -> Self {
        match self {
            Modification::AddAbility(ability) => {
                match crate::static_abilities::bind_chosen_protection_qualities(
                    &ability,
                    game,
                    chooser_source,
                    static_grant,
                ) {
                    Some(bound) => Modification::AddAbility(bound),
                    None => Modification::AddAbility(ability),
                }
            }
            Modification::AddAbilityGeneric(mut ability) => {
                if let crate::ability::AbilityKind::Static(static_ability) = &ability.kind
                    && let Some(bound) = crate::static_abilities::bind_chosen_protection_qualities(
                        static_ability,
                        game,
                        chooser_source,
                        static_grant,
                    )
                {
                    ability.kind = crate::ability::AbilityKind::Static(bound);
                }
                Modification::AddAbilityGeneric(ability)
            }
            other => other,
        }
    }

    /// "Only you may activate this ability" on a granted activated ability
    /// (Martyrdom): "you" is the controller of the granting effect, fixed as
    /// the grant resolves.
    pub(crate) fn bind_granting_player_activation(self, granter: PlayerId) -> Self {
        match self {
            Modification::AddAbilityGeneric(mut ability) => {
                if let crate::ability::AbilityKind::Activated(activated) = &mut ability.kind
                    && activated.timing == crate::ability::ActivationTiming::AnyTimeByGrantingPlayer(None)
                {
                    activated.timing =
                        crate::ability::ActivationTiming::AnyTimeByGrantingPlayer(Some(granter));
                }
                Modification::AddAbilityGeneric(ability)
            }
            other => other,
        }
    }

    pub fn pt_sublayer(&self) -> Option<PtSublayer> {
        match self {
            Modification::SetPower { sublayer, .. }
            | Modification::SetToughness { sublayer, .. }
            | Modification::SetPowerToughness { sublayer, .. } => Some(*sublayer),

            Modification::ModifyPower(_)
            | Modification::ModifyToughness(_)
            | Modification::ModifyPowerToughness { .. }
            | Modification::ModifyPowerToughnessValue { .. }
            | Modification::ModifyPowerToughnessByCreatureTypes { .. }
            | Modification::ModifyPowerToughnessByColorCount { .. } => Some(PtSublayer::Modifying),

            Modification::SwitchPowerToughness => Some(PtSublayer::Switching),

            _ => None,
        }
    }
}

/// A rules-text overlay used by text-changing effects such as text-box exchange.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBoxOverlay {
    pub compiled_card_text: Arc<str>,
    pub abilities: Vec<Ability>,
    /// The printed line each entry of `abilities` reads as (see `Object::ability_labels`).
    pub ability_labels: SharedVec<String>,
}

/// Lossless text-effect payload with explicit executable ability conversion.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct RetainedTextBoxOverlay<A> {
    pub compiled_card_text: String,
    pub abilities: Vec<A>,
    pub ability_labels: Vec<String>,
}

impl<A> RetainedTextBoxOverlay<A> {
    pub fn try_map_abilities<B, Error>(
        self,
        map: impl FnMut(A) -> Result<B, Error>,
    ) -> Result<RetainedTextBoxOverlay<B>, Error> {
        let Self {
            compiled_card_text,
            abilities,
            ability_labels,
        } = self;
        Ok(RetainedTextBoxOverlay {
            compiled_card_text,
            abilities: abilities
                .into_iter()
                .map(map)
                .collect::<Result<Vec<_>, _>>()?,
            ability_labels,
        })
    }
}

impl From<TextBoxOverlay> for RetainedTextBoxOverlay<Ability> {
    fn from(overlay: TextBoxOverlay) -> Self {
        let TextBoxOverlay {
            compiled_card_text,
            abilities,
            ability_labels,
        } = overlay;
        Self {
            compiled_card_text: compiled_card_text.to_string(),
            abilities,
            ability_labels: ability_labels.to_vec(),
        }
    }
}

impl From<RetainedTextBoxOverlay<Ability>> for TextBoxOverlay {
    fn from(overlay: RetainedTextBoxOverlay<Ability>) -> Self {
        let RetainedTextBoxOverlay {
            compiled_card_text,
            abilities,
            ability_labels,
        } = overlay;
        Self {
            compiled_card_text: compiled_card_text.into(),
            abilities,
            ability_labels: ability_labels.into(),
        }
    }
}

impl TextBoxOverlay {
    pub fn new(
        compiled_card_text: impl Into<Arc<str>>,
        abilities: impl Into<Vec<Ability>>,
    ) -> Self {
        Self {
            compiled_card_text: compiled_card_text.into(),
            abilities: abilities.into(),
            ability_labels: Default::default(),
        }
    }

    pub fn with_ability_labels(mut self, ability_labels: impl Into<SharedVec<String>>) -> Self {
        self.ability_labels = ability_labels.into();
        self
    }
}

/// A predicate duration cannot start again after it has ended (CR 611.2b).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum ContinuousDurationLatch {
    Started,
    Expired,
}

/// Manages all continuous effects in the game.
#[derive(Debug, Clone, Default)]
pub struct ContinuousEffectManager {
    /// All active continuous effects from resolved spells/abilities
    effects: Arc<Vec<ContinuousEffect>>,

    /// Continuous effects generated from static abilities on permanents.
    /// These are regenerated periodically and don't need explicit removal.
    /// Per Rule 611.3a, these apply dynamically.
    static_ability_effects: Arc<Vec<ContinuousEffect>>,

    /// Next effect ID to assign
    next_id: u64,

    /// Native identities reserved by a prospective entry, then consumed once
    /// by its committed copy effect. Game checkpoints retain this set.
    reserved_entry_ids: HashSet<ContinuousEffectId>,

    /// Next group ID to assign to layer-parts of one resolved effect.
    next_group_id: u64,

    /// Current timestamp (for ordering)
    current_timestamp: u64,

    /// Monotonic revision for effect-list changes that can invalidate cached
    /// characteristic calculations.
    revision: u64,

    /// CR 611.2b latch state for predicate-bearing durations. This is
    /// interior-mutable because calculated-characteristic queries are the
    /// point at which a current-state predicate can first be observed false.
    /// Cloning a game clones this map, so simulations do not mutate the
    /// authoritative game's duration state.
    latched_duration_states: RefCell<FxMap<ContinuousEffectId, LatchedDurationState>>,

    /// Checkpoints share the timestamp indexes and their journal as one
    /// unit until entry, attachment or counter activity changes a timestamp.
    timestamps: crate::cow::CowArc<EffectTimestamps>,

    /// First entry timestamp of the open simultaneous action, when one is open.
    open_entry_moment: Option<Option<u64>>,

    /// Object-membership revision at which resolved effects were last checked
    /// for locked sets whose objects have all ceased to exist.
    retired_locked_scan_revision: u64,
}

#[derive(Debug, Clone, Default)]
struct EffectTimestamps {
    // === Timestamp tracking per Rule 613.7 ===
    /// Timestamps for when objects entered their current zone.
    /// Per Rule 613.7d, objects get a timestamp when entering a zone.
    object_entry_timestamps: crate::FxPersistentMap<ObjectId, u64>,

    /// Timestamps for when counters were last modified on objects.
    /// Per Rule 613.7c, counters of the same type share a timestamp
    /// that's updated when new counters are added.
    counter_timestamps: crate::FxPersistentMap<(ObjectId, CounterType), u64>,

    /// Timestamps for when auras/equipment became attached.
    /// Per Rule 613.7e, attachments get a new timestamp when attached.
    attachment_timestamps: crate::FxPersistentMap<ObjectId, u64>,
    /// Reconfigure creates one layer-4 effect for the lifetime of this attachment.
    reconfigure_effects: crate::FxPersistentMap<ObjectId, ContinuousEffectId>,
    /// Attachments made by a single simultaneous action share this moment,
    /// independently of the order assigned to their layer timestamps (CR 702.16p).
    attachment_moments: crate::FxPersistentMap<ObjectId, u64>,

    /// CR 704.5k measures how long a permanent has had the world supertype.
    /// Objects that entered during one simultaneous action share that moment
    /// even though CR 613.7m gives them distinct, ordered timestamps. Absent
    /// entries use the object's own entry timestamp.
    object_entry_moments: crate::FxPersistentMap<ObjectId, u64>,

    /// Objects whose entry, counter or attachment timestamp changed, for
    /// indexes that skip unchanged objects (never gameplay state).
    timestamp_changes: crate::incremental::ChangeJournal<ObjectId>,
}

/// Entry-only projections are removed between preparation and commit while
/// retaining their registration identities and duration-latch state.
#[derive(Debug)]
pub(crate) struct SuspendedEntryEffects {
    effects: Vec<ContinuousEffect>,
    latches: FxMap<ContinuousEffectId, ContinuousDurationLatch>,
}

type LatchedDurationState = ContinuousDurationLatch;

impl ContinuousEffectManager {
    /// Create a new empty manager.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reserve one native acquisition before an as-entry choice runs. The
    /// reservation is absent from active layers until a prospective clone or
    /// the real commit consumes it.
    pub(crate) fn reserve_entry_effect(&mut self) -> ContinuousEffectId {
        let id = ContinuousEffectId::new(self.next_id);
        self.next_id = self.next_id.checked_add(1)
            .expect("continuous effect registration identity exhausted");
        self.reserved_entry_ids.insert(id);
        id
    }

    pub(crate) fn add_reserved_entry_effect(
        &mut self,
        id: ContinuousEffectId,
        effect: ContinuousEffect,
    ) -> Result<ContinuousEffectId, crate::effects::ExecutionError> {
        if !self.reserved_entry_ids.remove(&id) {
            return Err(crate::effects::ExecutionError::IncompleteEvidence(
                "entry copy lost its reserved native acquisition".into()));
        }
        Ok(self.add_effect_with_identity(id, effect))
    }

    /// Add a new continuous effect.
    pub fn add_effect(&mut self, effect: ContinuousEffect) -> ContinuousEffectId {
        let id = ContinuousEffectId::new(self.next_id);
        self.next_id = self.next_id.checked_add(1)
            .expect("continuous effect registration identity exhausted");
        self.add_effect_with_identity(id, effect)
    }

    fn add_effect_with_identity(&mut self, id: ContinuousEffectId, mut effect: ContinuousEffect)
        -> ContinuousEffectId
    {
        effect.id = id;
        effect.registration_id = Some(id);
        if matches!(
            effect.duration,
            Until::YourNextUpkeepEnd | Until::EndOfCombatOnYourNextTurn
        ) {
            // Arm the duration at the actual upkeep or turn start. Skipped
            // and additional turns or steps can change that boundary.
            effect.expires_end_of_turn = u32::MAX;
        }
        if effect.timestamp == 0 {
            effect.timestamp = self.next_timestamp();
        }

        if matches!(
            effect.duration,
            Until::ForAsLongAs(_) | Until::YouStopControllingThis
        ) {
            self.latched_duration_states
                .get_mut()
                .insert(id, LatchedDurationState::Started);
        }
        Arc::make_mut(&mut self.effects).push(effect);
        self.revision += 1;
        id
    }

    /// CR 400.7: an object that changes zones becomes a new object, so a
    /// resolved effect locked only to objects that no longer exist can never
    /// apply again (CR 611.2c). Remove such effects so "for the rest of the
    /// game" effects do not accumulate. Locked sets with any live member are
    /// left untouched: granted abilities take their identity from the whole
    /// descriptor. Run this only between actions, after zone moves have
    /// redirected effects that follow an object to its new identity.
    /// Returns whether any effect was removed.
    pub(crate) fn remove_effects_with_retired_locked_targets(
        &mut self,
        membership_revision: u64,
        is_live: impl Fn(ObjectId) -> bool,
    ) -> bool {
        if self.retired_locked_scan_revision == membership_revision {
            return false;
        }
        self.retired_locked_scan_revision = membership_revision;
        let retired = |effect: &ContinuousEffect| {
            matches!(
                &effect.source_type,
                EffectSourceType::Resolution { locked_targets }
                    if !locked_targets.is_empty()
                        && locked_targets.iter().all(|id| !is_live(*id))
            )
        };
        let ids: Vec<ContinuousEffectId> = self
            .effects
            .iter()
            .filter(|effect| retired(effect))
            .map(|effect| effect.id)
            .collect();
        if ids.is_empty() {
            return false;
        }
        Arc::make_mut(&mut self.effects).retain(|effect| !ids.contains(&effect.id));
        let latches = self.latched_duration_states.get_mut();
        for id in &ids {
            latches.remove(id);
        }
        self.revision += 1;
        true
    }

    /// Allocate a shared group id for multiple layer-parts of one effect.
    pub fn next_effect_group_id(&mut self) -> ContinuousEffectGroupId {
        self.next_group_id += 1;
        ContinuousEffectGroupId::runtime(self.next_group_id)
    }

    /// Remove an effect by ID.
    pub fn remove_effect(&mut self, id: ContinuousEffectId) {
        let effects = Arc::make_mut(&mut self.effects);
        let before = effects.len();
        effects.retain(|e| e.id != id);
        if effects.len() != before {
            self.latched_duration_states.get_mut().remove(&id);
            self.revision += 1;
        }
    }

    pub(crate) fn suspend_entry_effects(&mut self, ids: &[ContinuousEffectId]) -> SuspendedEntryEffects {
        let mut suspended = Vec::new();
        Arc::make_mut(&mut self.effects).retain(|effect| {
            if ids.contains(&effect.id) { suspended.push(effect.clone()); false } else { true }
        });
        let mut latches = FxMap::default();
        for effect in &suspended {
            if let Some(latch) = self.latched_duration_states.get_mut().remove(&effect.id) {
                latches.insert(effect.id, latch);
            }
        }
        if !suspended.is_empty() { self.revision += 1; }
        SuspendedEntryEffects { effects: suspended, latches }
    }

    pub(crate) fn restore_entry_effects(&mut self, suspended: SuspendedEntryEffects)
        -> Result<(), crate::effects::ExecutionError> {
        if suspended.effects.iter().any(|effect| self.effects.iter().any(|active| active.id == effect.id)) {
            return Err(crate::effects::ExecutionError::InternalError("entry projection was restored twice".into()));
        }
        if !suspended.effects.is_empty() { self.revision += 1; }
        Arc::make_mut(&mut self.effects).extend(suspended.effects);
        self.latched_duration_states.get_mut().extend(suspended.latches);
        Ok(())
    }

    /// Give the listed effects new timestamps, preserving their relative order
    /// (CR 613.7k: stickers are restamped right after their object).
    pub(crate) fn restamp_effects(&mut self, ids: &[ContinuousEffectId]) {
        if ids.is_empty() {
            return;
        }
        let mut stamped: Vec<(u64, ContinuousEffectId)> = self
            .effects
            .iter()
            .filter(|effect| ids.contains(&effect.id))
            .map(|effect| (effect.timestamp, effect.id))
            .collect();
        if stamped.is_empty() {
            return;
        }
        stamped.sort_unstable_by_key(|(timestamp, id)| (*timestamp, id.0));
        let fresh: Vec<(ContinuousEffectId, u64)> = stamped
            .into_iter()
            .map(|(_, id)| (id, self.next_timestamp()))
            .collect();
        let effects = Arc::make_mut(&mut self.effects);
        for (id, timestamp) in fresh {
            if let Some(effect) = effects.iter_mut().find(|effect| effect.id == id) {
                effect.timestamp = timestamp;
            }
        }
        self.revision += 1;
    }

    /// An entering composite has its components' stickers while replacements
    /// inspect it. The original card keeps the same sticker occurrence too;
    /// this projection neither moves it nor allocates another ability identity.
    pub(crate) fn project_sticker_onto_entry(&mut self, id: ContinuousEffectId, original: ObjectId, entrant: ObjectId, zone: Zone) {
        if let Some(effect) = Arc::make_mut(&mut self.effects).iter_mut().find(|effect| effect.id == id) {
            effect.applies_to = EffectTarget::Filter(ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                zone: Some(zone),
                any_of: vec![ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields { specific: Some(original), ..Default::default() }),
                             ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields { specific: Some(entrant), ..Default::default() })],
                ..Default::default()
            }));
            effect.source_type = EffectSourceType::Resolution { locked_targets: vec![original, entrant] };
            self.revision += 1;
        }
    }

    /// Move only the persistent sticker effect to the card's new public-zone identity.
    pub fn retarget_sticker(&mut self, id: ContinuousEffectId, object: ObjectId) {
        if let Some(effect) = Arc::make_mut(&mut self.effects)
            .iter_mut()
            .find(|effect| effect.id == id)
        {
            effect.source = object;
            effect.applies_to = EffectTarget::Specific(object);
            effect.source_type = EffectSourceType::Resolution {
                locked_targets: vec![object],
            };
            self.revision += 1;
        }
    }

    /// Remove all effects from a specific source.
    /// Retire descriptors that require this exact source instance. Resolved
    /// effects and explicitly retained lingering statics keep their duration.
    pub(crate) fn remove_source_bound_static_effects(&mut self, source: ObjectId) {
        let ids: Vec<_> = self.effects.iter()
            .filter(|effect| effect.has_source_controller_context()
                && effect.source_controller_context_host() == source)
            .map(|effect| effect.id).collect();
        for id in ids {
            self.remove_effect(id);
        }
    }

    pub fn remove_effects_from_source(&mut self, source: ObjectId) {
        let effects = Arc::make_mut(&mut self.effects);
        let removed_ids: Vec<_> = effects
            .iter()
            .filter(|effect| effect.source == source)
            .map(|effect| effect.id)
            .collect();
        let before = effects.len();
        effects.retain(|e| e.source != source);
        if effects.len() != before {
            let states = self.latched_duration_states.get_mut();
            for id in removed_ids {
                states.remove(&id);
            }
            self.revision += 1;
        }
    }

    fn latched_duration_is_expired(&self, id: ContinuousEffectId) -> bool {
        self.latched_duration_states
            .borrow()
            .get(&id)
            .is_some_and(|state| *state == LatchedDurationState::Expired)
    }

    fn expire_latched_duration(&self, id: ContinuousEffectId) {
        if let Some(state) = self.latched_duration_states.borrow_mut().get_mut(&id) {
            *state = LatchedDurationState::Expired;
        }
    }

    /// CR 702.26e: a battlefield-presence duration ends when its exact object
    /// phases out, even if no characteristic query occurs before it phases in.
    /// This transition proof requires no recursive characteristic discovery.
    pub(crate) fn expire_presence_durations_for_phased_objects(&self, objects: &[ObjectId]) {
        fn loses_presence(
            predicate: &ironsmith_core::ContinuousDurationPredicate,
            objects: &[ObjectId],
        ) -> bool {
            use ironsmith_core::{
                ContinuousDurationObject as Object, ContinuousDurationPredicate as Predicate,
            };
            match predicate {
                Predicate::All(parts) => parts.iter().any(|part| loses_presence(part, objects)),
                Predicate::ObjectOnBattlefield(Object::Specific(id)) => objects.contains(id),
                _ => false,
            }
        }
        for effect in self.effects.iter() {
            let ends = match &effect.duration {
                Until::ForAsLongAs(predicate) => loses_presence(predicate, objects),
                Until::YouStopControllingThis => objects.contains(&effect.source),
                _ => false,
            };
            if ends {
                self.expire_latched_duration(effect.id);
            }
        }
    }

    /// Transfer the selected continuous effects to a new permanent identity.
    /// Callers select only entry-program effects or a rules-defined exception
    /// to the ordinary loss of effects across zone changes.
    pub(crate) fn retarget_entry_effects(
        &mut self,
        ids: &[ContinuousEffectId],
        old: ObjectId,
        new: ObjectId,
    ) {
        let mut changed = false;
        for effect in Arc::make_mut(&mut self.effects)
            .iter_mut()
            .filter(|e| ids.contains(&e.id))
        {
            if effect.source == old {
                effect.source = new;
                changed = true;
            }
            // An as-entry copy can last until this permanent turns face
            // down. Bind the duration to the same battlefield incarnation
            // as the copy target, not the spell that ceased to exist.
            if let Until::ForAsLongAs(ironsmith_core::ContinuousDurationPredicate::ObjectFaceUp(
                ironsmith_core::ContinuousDurationObject::Specific(id),
            )) = &mut effect.duration
                && *id == old
            {
                *id = new;
                changed = true;
            }
            if let Some(owner) = effect.linked_exile_self_grant_owner.as_mut()
                && owner.host == old
            {
                owner.host = new;
                changed = true;
            }
            match &mut effect.applies_to {
                EffectTarget::Specific(id) | EffectTarget::AttachedTo(id) if *id == old => {
                    *id = new;
                    changed = true;
                }
                _ => {}
            }
            if let EffectSourceType::Resolution { locked_targets } = &mut effect.source_type {
                for target in locked_targets {
                    if *target == old {
                        *target = new;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.revision += 1;
        }
    }

    /// CR 400.7a: resolved characteristic/control changes follow a permanent
    /// spell to the permanent it becomes. Only perpetual grants follow their
    /// recipient through other zone changes. Static effects keep their own scope.
    pub(crate) fn retarget_resolved_effects(
        &mut self,
        old: ObjectId,
        new: ObjectId,
        resolving_permanent: bool,
    ) {
        let ids = self
            .effects
            .iter()
            .filter(|effect| resolving_permanent || effect.duration == Until::Perpetual)
            .filter_map(|effect| {
                let EffectSourceType::Resolution { locked_targets } = &effect.source_type else {
                    return None;
                };
                (locked_targets.contains(&old)
                    || matches!(effect.applies_to, EffectTarget::Specific(id) if id == old))
                .then_some(effect.id)
            })
            .collect::<Vec<_>>();
        if !ids.is_empty() {
            self.retarget_entry_effects(&ids, old, new);
        }
    }

    /// CR 702.140f: effects that modified a mutating creature spell apply to
    /// the merged permanent it becomes.  The target permanent keeps its object
    /// identity, so rewrite only references to the former stack object.
    pub fn retarget_merged_spell(&mut self, spell: ObjectId, permanent: ObjectId) {
        let effects = Arc::make_mut(&mut self.effects);
        let mut changed = false;
        for effect in effects {
            if effect.source == spell {
                effect.source = permanent;
                changed = true;
            }
            match &mut effect.applies_to {
                EffectTarget::Specific(id) | EffectTarget::AttachedTo(id) if *id == spell => {
                    *id = permanent;
                    changed = true;
                }
                _ => {}
            }
            if let EffectSourceType::Resolution { locked_targets } = &mut effect.source_type {
                for target in locked_targets {
                    if *target == spell {
                        *target = permanent;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.revision += 1;
        }
    }

    /// Apply the continuous-effect parts of the multiplayer leave-game rules.
    ///
    /// CR 800.4a ends only effects that give the departing player control; a
    /// resolved effect does not otherwise end merely because its controller
    /// left. CR 800.4m makes turn-relative durations owned by that player last
    /// until the turn in question would have begun.
    pub fn prepare_for_departing_player(
        &mut self,
        player: PlayerId,
        last_turn_before_boundary: u32,
    ) {
        let effects = Arc::make_mut(&mut self.effects);
        let before = effects.len();
        effects.retain(
            |effect| !matches!(effect.modification, Modification::ChangeController(p) if p == player),
        );
        let mut duration_changed = false;
        for effect in effects.iter_mut().filter(|effect| {
            effect.controller == player
                && (matches!(
                        effect.duration,
                        Until::YourNextTurn
                            | Until::YourNextTurnEnd
                            | Until::YourNextUpkeep
                            | Until::YourNextUpkeepEnd
                            | Until::ControllersNextUntapStep
                    )
                    || (effect.duration == Until::EndOfCombatOnYourNextTurn
                        && effect.expires_end_of_turn == u32::MAX)
                )
        }) {
            effect.duration = Until::YourNextTurnEnd;
            effect.expires_end_of_turn = last_turn_before_boundary;
            duration_changed = true;
        }
        if effects.len() != before || duration_changed {
            self.revision += 1;
        }
    }

    /// Remove effects from a specific source with the given duration.
    pub fn remove_effects_from_source_with_duration(
        &mut self,
        source: ObjectId,
        duration: Until,
    ) -> bool {
        let effects = Arc::make_mut(&mut self.effects);
        let before = effects.len();
        effects.retain(|e| !(e.source == source && e.duration == duration));
        let removed = effects.len() != before;
        if removed {
            self.revision += 1;
        }
        removed
    }

    /// Remove turn-relative effects whose duration ended at this turn boundary.
    ///
    /// CR 611.2a: an "until your next turn" effect ends when the
    /// controller's next turn begins. Step-relative durations have their
    /// own step boundaries.
    pub fn expire_at_turn_start(
        &mut self,
        turn_number: u32,
        active_players: &[PlayerId],
    ) {
        let expired = |effect: &ContinuousEffect| match effect.duration {
            Until::YourNextTurn => {
                turn_number > effect.expires_end_of_turn
                    && active_players.contains(&effect.controller)
            }
            Until::NextEndStep | Until::YourNextEndStep => turn_number > effect.expires_end_of_turn,
            Until::YourNextUpkeepEnd => turn_number > effect.expires_end_of_turn,
            _ => false,
        };
        let starts_now = |effect: &ContinuousEffect| {
            effect.duration == Until::EndOfCombatOnYourNextTurn
                && effect.expires_end_of_turn == u32::MAX
                && active_players.contains(&effect.controller)
        };
        if !self
            .effects
            .iter()
            .any(|effect| expired(effect) || starts_now(effect))
        {
            return;
        }
        let effects = Arc::make_mut(&mut self.effects);
        let states = self.latched_duration_states.get_mut();
        effects.retain_mut(|effect| {
            if expired(effect) {
                states.remove(&effect.id);
                return false;
            }
            if starts_now(effect) {
                // Keep this exact turn even if its combat is skipped.
                effect.expires_end_of_turn = turn_number;
            }
            true
        });
        self.revision += 1;
    }

    /// CR 611.2a / 500.7: "until the end of your next turn" stores a predicted
    /// turn number. Re-anchor it at each turn start: the controller's real next
    /// turn may come earlier (their own extra turn) or later (an extra turn for
    /// someone else was inserted). See [`correct_next_turn_end_prediction`].
    pub fn correct_next_turn_end_predictions(
        &mut self,
        turn_number: u32,
        active_players: &[PlayerId],
        players_in_game: &[PlayerId],
    ) {
        let needs_change = |effect: &ContinuousEffect| {
            matches!(effect.duration, Until::YourNextTurnEnd)
                && next_turn_end_prediction_correction(
                    effect.expires_end_of_turn,
                    effect.controller,
                    turn_number,
                    active_players,
                    players_in_game,
                )
                .is_some()
        };
        if !self.effects.iter().any(needs_change) {
            return;
        }
        let effects = Arc::make_mut(&mut self.effects);
        for effect in effects.iter_mut() {
            if matches!(effect.duration, Until::YourNextTurnEnd)
                && let Some(expires) = next_turn_end_prediction_correction(
                    effect.expires_end_of_turn,
                    effect.controller,
                    turn_number,
                    active_players,
                    players_in_game,
                )
            {
                effect.expires_end_of_turn = expires;
            }
        }
        self.revision += 1;
    }

    /// End start-of-upkeep durations and arm end-of-upkeep durations. Effects
    /// created after this boundary wait for the next actual occurrence.
    pub fn mark_upkeep_began(&mut self, player: PlayerId, turn_number: u32) {
        let reaches_boundary = |effect: &ContinuousEffect| {
            effect.controller == player
                && (effect.duration == Until::YourNextUpkeep
                    || (effect.duration == Until::YourNextUpkeepEnd
                        && effect.expires_end_of_turn == u32::MAX))
        };
        if !self.effects.iter().any(&reaches_boundary) {
            return;
        }
        let states = self.latched_duration_states.get_mut();
        Arc::make_mut(&mut self.effects).retain_mut(|effect| {
            if !reaches_boundary(effect) {
                return true;
            }
            if effect.duration == Until::YourNextUpkeep {
                states.remove(&effect.id);
                return false;
            }
            effect.expires_end_of_turn = turn_number;
            true
        });
        self.revision += 1;
    }

    /// End the armed duration once, so a later upkeep cannot reactivate it.
    pub fn expire_at_upkeep_end(&mut self, players: &[PlayerId]) {
        let effects = Arc::make_mut(&mut self.effects);
        let before = effects.len();
        effects.retain(|effect| !(effect.duration == Until::YourNextUpkeepEnd
            && effect.expires_end_of_turn != u32::MAX && players.contains(&effect.controller)));
        if effects.len() != before {
            self.revision += 1;
        }
    }

    /// Remove all effects whose outer duration ends with the current turn.
    pub fn cleanup_end_of_turn(&mut self) {
        self.cleanup_ending_turn(None, &[]);
    }

    pub(crate) fn cleanup_ending_turn(&mut self, turn: Option<u32>, players_in_game: &[PlayerId]) {
        let effects = Arc::make_mut(&mut self.effects);
        let before = effects.len();
        effects.retain(|effect| {
            // CR 514.2. The prediction is corrected at every turn start.
            // Retire the effect now, before cleanup SBAs and priority.
            // A departed player's effects instead last until that turn would
            // have begun, so they outlive the preceding cleanup (CR 800.4m).
            !(effect.duration == Until::YourNextTurnEnd
                && turn == Some(effect.expires_end_of_turn)
                && players_in_game.contains(&effect.controller))
            && !(effect.duration == Until::YourNextUpkeepEnd && effect.expires_end_of_turn != u32::MAX)
            && !matches!(
                effect.duration,
                Until::EndOfTurn | Until::EndOfTurnOrAnyPlayerRolls { .. }
            )
        });
        if effects.len() != before {
            self.revision += 1;
        }
    }

    /// Remove all effects whose duration ends with the current combat.
    pub fn cleanup_end_of_combat(&mut self, completed_combat_turn: Option<u32>) {
        let effects = Arc::make_mut(&mut self.effects);
        let before = effects.len();
        effects.retain(|effect| match effect.duration {
            Until::EndOfCombat => false,
            Until::EndOfCombatOnYourNextTurn => {
                Some(effect.expires_end_of_turn) != completed_combat_turn
            }
            _ => true,
        });
        if effects.len() != before {
            self.revision += 1;
        }
    }

    /// Get all effects that apply to a specific object.
    pub fn effects_for_object(&self, object_id: ObjectId) -> Vec<&ContinuousEffect> {
        self.effects
            .iter()
            .filter(|e| match &e.applies_to {
                EffectTarget::Specific(id) => *id == object_id,
                EffectTarget::Source => e.source == object_id,
                // For filter-based effects, caller needs to check the filter
                _ => true,
            })
            .collect()
    }

    /// Get registered effects sorted by layer and timestamp for application.
    ///
    /// This returns only effects registered from resolved spells/abilities.
    /// It does NOT include effects generated from static abilities on permanents
    /// (anthems, ability grants, etc.). For a complete view that includes static
    /// ability effects, use `get_all_continuous_effects()` from static_ability_processor.
    pub fn effects_sorted(&self) -> Vec<&ContinuousEffect> {
        // Only return registered effects (not static ability effects)
        let mut effects: Vec<_> = self.effects.iter().collect();

        // Sort by layer, sublayer, timestamp
        effects.sort_by(|a, b| {
            let layer_cmp = a.modification.layer().cmp(&b.modification.layer());
            if layer_cmp != std::cmp::Ordering::Equal {
                return layer_cmp;
            }

            // Within same layer, sort by sublayer for P/T
            if a.modification.layer() == Layer::PowerToughness {
                let sublayer_cmp = a
                    .modification
                    .pt_sublayer()
                    .cmp(&b.modification.pt_sublayer());
                if sublayer_cmp != std::cmp::Ordering::Equal {
                    return sublayer_cmp;
                }
            }

            // CR 613.2: characteristic-defining effects apply before other
            // effects in their layer (and the CR 305.7 land-type ability
            // loss before the remaining ability-layer effects).
            let precedence_cmp = effect_layer_precedence(a).cmp(&effect_layer_precedence(b));
            if precedence_cmp != std::cmp::Ordering::Equal {
                return precedence_cmp;
            }

            // Within same layer/sublayer, sort by timestamp
            a.timestamp.cmp(&b.timestamp)
        });
        effects
    }

    /// Set the static ability effects.
    ///
    /// These are effects generated from static abilities on permanents
    /// (anthems, abilities that grant abilities, etc.). They are regenerated
    /// periodically and don't need explicit add/remove calls.
    ///
    /// Per Rule 611.3a, static ability effects apply dynamically.
    pub fn set_static_ability_effects(&mut self, effects: Vec<ContinuousEffect>) {
        if self.static_ability_effects.as_slice() == effects.as_slice() {
            return;
        }
        self.static_ability_effects = Arc::new(effects);
        self.revision += 1;
    }

    /// Get the static ability effects (for iteration/inspection).
    pub fn static_ability_effects(&self) -> &[ContinuousEffect] {
        self.static_ability_effects.as_slice()
    }

    /// Get the registered continuous effects (non-static).
    pub fn effects(&self) -> &[ContinuousEffect] {
        self.effects.as_slice()
    }

    /// Get the next effect id (for deterministic state hashing).
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Allocate from the shared clock for effects, object entry and live
    /// ability acquisitions. Native state clones preserve the next value.
    pub(crate) fn next_timestamp(&mut self) -> u64 {
        self.current_timestamp += 1;
        self.current_timestamp
    }

    /// Advance the timestamp (call when events occur that need ordering).
    pub fn advance_timestamp(&mut self) {
        self.current_timestamp += 1;
    }

    /// Get current timestamp.
    pub fn current_timestamp(&self) -> u64 {
        self.current_timestamp
    }

    // === Timestamp tracking methods per Rule 613.7 ===

    /// Record when an object enters a zone.
    /// Per Rule 613.7d, the object gets a timestamp at this moment.
    pub fn record_entry(&mut self, object_id: ObjectId) {
        let ts = self.next_timestamp();
        self.timestamps.object_entry_timestamps.insert(object_id, ts);
        self.timestamps.timestamp_changes.record(object_id);
        if let Some(moment) = self.open_entry_moment.as_mut() {
            let moment = *moment.get_or_insert(ts);
            self.timestamps.object_entry_moments.insert(object_id, moment);
        } else {
            self.timestamps.object_entry_moments.remove(&object_id);
        }
    }

    /// Entries recorded until [`Self::end_simultaneous_entry_moment`] happened
    /// in one event (CR 603.2c) and so share their entry moment.
    pub(crate) fn begin_simultaneous_entry_moment(&mut self) {
        self.open_entry_moment = Some(None);
    }

    pub(crate) fn end_simultaneous_entry_moment(&mut self) {
        self.open_entry_moment = None;
    }

    /// The moment the object entered its current zone, shared by every object
    /// that entered in the same simultaneous action (CR 704.5k ties).
    pub fn get_entry_moment(&self, object_id: ObjectId) -> Option<u64> {
        self.timestamps.object_entry_moments
            .get(&object_id)
            .copied()
            .or_else(|| self.get_entry_timestamp(object_id))
    }

    /// Record when counters are added to an object.
    /// Per Rule 613.7c, counters share a timestamp that's updated when new counters are added.
    pub fn record_counter_change(&mut self, object_id: ObjectId, counter_type: CounterType) {
        let ts = self.next_timestamp();
        self.timestamps.counter_timestamps
            .insert((object_id, counter_type), ts);
        self.timestamps.timestamp_changes.record(object_id);
    }

    /// Record when an aura/equipment becomes attached.
    /// Per Rule 613.7e, attachments get a new timestamp when attached.
    pub fn record_attachment(&mut self, attachment_id: ObjectId) {
        let ts = self.next_timestamp();
        self.timestamps.attachment_timestamps.insert(attachment_id, ts);
        if let Some(moment) = self.open_entry_moment.as_mut() {
            self.timestamps.attachment_moments.insert(attachment_id, *moment.get_or_insert(ts));
        } else {
            self.timestamps.attachment_moments.remove(&attachment_id);
        }
        self.timestamps.timestamp_changes.record(attachment_id);
    }

    /// CR 702.151b creates a continuous effect when the permanent attaches.
    /// It survives losing reconfigure, but a later animation can override it.
    pub(crate) fn begin_reconfigure(&mut self, attachment: ObjectId, controller: PlayerId) {
        let mut effect = ContinuousEffect::from_resolution(
            attachment,
            controller,
            vec![attachment],
            Modification::RemoveCardTypes(vec![CardType::Creature]),
        );
        effect.timestamp = self.get_attachment_timestamp(attachment)
            .expect("attachment timestamp recorded before reconfigure");
        let id = self.add_effect(effect);
        self.timestamps.reconfigure_effects.insert(attachment, id);
    }

    pub(crate) fn end_reconfigure(&mut self, attachment: ObjectId) {
        if let Some(id) = self.timestamps.reconfigure_effects.remove(&attachment) {
            self.remove_effect(id);
        }
    }

    /// Get the timestamp for when an object entered its current zone.
    pub fn get_entry_timestamp(&self, object_id: ObjectId) -> Option<u64> {
        self.timestamps.object_entry_timestamps.get(&object_id).copied()
    }

    /// Timestamp of the object's current characteristics for static effects.
    /// Attachments and face changes can refresh it without a zone change.
    pub fn get_object_timestamp(&self, object_id: ObjectId) -> Option<u64> {
        self.get_entry_timestamp(object_id)
            .into_iter()
            .chain(self.get_attachment_timestamp(object_id))
            .max()
    }

    /// Give an object a fresh timestamp after it turns face up or face down.
    pub fn record_face_change(&mut self, object_id: ObjectId) {
        let ts = self.next_timestamp();
        self.timestamps.object_entry_timestamps.insert(object_id, ts);
        self.timestamps.object_entry_moments.remove(&object_id);
        self.timestamps.timestamp_changes.record(object_id);
    }

    /// Get the timestamp for an object's counters.
    /// If no specific counter timestamp exists, returns the entry timestamp.
    pub fn get_counter_timestamp(
        &self,
        object_id: ObjectId,
        counter_type: CounterType,
    ) -> Option<u64> {
        self.timestamps.counter_timestamps
            .get(&(object_id, counter_type))
            .copied()
            .or_else(|| self.timestamps.object_entry_timestamps.get(&object_id).copied())
    }

    /// Latest timestamp among an object's counter types, for combined P/T
    /// counter application where the arithmetic is commutative.
    pub fn get_latest_counter_timestamp(&self, object_id: ObjectId) -> Option<u64> {
        self.timestamps.counter_timestamps
            .iter()
            .filter_map(|((id, _), timestamp)| (*id == object_id).then_some(*timestamp))
            .max()
            .or_else(|| self.timestamps.object_entry_timestamps.get(&object_id).copied())
    }

    pub(crate) fn attachment_moment(&self, attachment: ObjectId) -> Option<u64> {
        self.timestamps.attachment_moments.get(&attachment).copied()
            .or_else(|| self.get_attachment_timestamp(attachment))
            .or_else(|| self.get_entry_moment(attachment))
    }

    /// Get the timestamp for when an attachment became attached.
    pub fn get_attachment_timestamp(&self, attachment_id: ObjectId) -> Option<u64> {
        self.timestamps.attachment_timestamps.get(&attachment_id).copied()
    }

    /// Remove timestamp tracking for an object (when it leaves the zone).
    pub fn remove_timestamps(&mut self, object_id: ObjectId) {
        self.end_reconfigure(object_id);
        self.timestamps.object_entry_timestamps.remove(&object_id);
        self.timestamps.object_entry_moments.remove(&object_id);
        self.timestamps.counter_timestamps
            .retain(|(id, _), _| *id != object_id);
        self.timestamps.attachment_timestamps.remove(&object_id);
        self.timestamps.attachment_moments.remove(&object_id);
        self.timestamps.timestamp_changes.record(object_id);
    }

    /// The position in the timestamp-change journal (see `timestamp_changes`).
    pub(crate) fn timestamp_cursor(&self) -> crate::incremental::ChangeCursor {
        self.timestamps.timestamp_changes.cursor()
    }

    /// Objects whose timestamps changed since `cursor`; `None` if unknown.
    pub(crate) fn timestamp_changes_since(
        &self,
        cursor: &crate::incremental::ChangeCursor,
    ) -> Option<Vec<ObjectId>> {
        self.timestamps.timestamp_changes.since(cursor)
    }
}

// === Builder functions for common continuous effects ===

impl ContinuousEffect {
    /// Regenerated static descriptors use the current controller of their host.
    /// Resolution effects and lingering statics (whose origins are cleared on
    /// leaving) retain their captured controller context.
    pub(crate) fn has_source_controller_context(&self) -> bool {
        self.originating_static_ability.is_some()
            && matches!(
                self.source_type,
                EffectSourceType::StaticAbility
                    | EffectSourceType::CharacteristicDefining
                    | EffectSourceType::Copy
            )
    }

    pub(crate) fn source_controller_context_host(&self) -> ObjectId {
        self.originating_ability
            .as_ref()
            .map_or(self.source, |origin| origin.host)
    }

    /// Create a new continuous effect.
    /// Defaults to `StaticAbility` source type.
    pub fn new(
        source: ObjectId,
        controller: PlayerId,
        applies_to: EffectTarget,
        modification: Modification,
    ) -> Self {
        Self {
            id: ContinuousEffectId(0), // Will be set when added to manager
            registration_id: None,
            source,
            controller,
            applies_to,
            modification,
            live_copy_source: None,
            timestamp: 0, // Will be set when added to manager
            group: None,
            duration: Until::Forever,
            expires_end_of_turn: u32::MAX,
            condition: None,
            source_type: EffectSourceType::default(),
            originating_static_ability: None,
            originating_ability: None,
            linked_exile_self_grant_owner: None,
        }
    }

    /// Set the duration.
    pub fn until(mut self, duration: Until) -> Self {
        self.duration = duration;
        self
    }

    /// Set the turn anchor used by turn-based durations.
    pub fn with_expires_end_of_turn(mut self, expires_end_of_turn: u32) -> Self {
        self.expires_end_of_turn = expires_end_of_turn;
        self
    }

    /// Set the shared group id for multi-layer parts of one effect.
    pub fn with_group(mut self, group: ContinuousEffectGroupId) -> Self {
        self.group = Some(group);
        self
    }

    /// Set a condition.
    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }

    /// Set the source type.
    pub fn with_source_type(mut self, source_type: EffectSourceType) -> Self {
        self.source_type = source_type;
        self
    }

    /// Record which static ability generated this effect.
    pub fn with_originating_static_ability(mut self, ability: StaticAbility) -> Self {
        self.originating_static_ability = Some(ability);
        self
    }

    /// Create a resolution effect that locks targets (from a resolving spell/ability).
    /// Per Rule 611.2c, these effects only apply to the specific targets chosen at resolution.
    pub fn from_resolution(
        source: ObjectId,
        controller: PlayerId,
        locked_targets: Vec<ObjectId>,
        modification: Modification,
    ) -> Self {
        Self::new(
            source,
            controller,
            EffectTarget::AllPermanents, // Will be filtered by locked_targets
            modification,
        )
        .with_source_type(EffectSourceType::Resolution { locked_targets })
    }

    /// Create a +N/+M effect from a resolving spell/ability.
    /// Per Rule 611.2c, this only applies to the target chosen at resolution.
    pub fn pump(
        source: ObjectId,
        controller: PlayerId,
        target: ObjectId,
        power: i32,
        toughness: i32,
        duration: Until,
    ) -> Self {
        Self::from_resolution(
            source,
            controller,
            vec![target],
            Modification::ModifyPowerToughness { power, toughness },
        )
        .until(duration)
    }

    /// Create an anthem effect (+N/+M to filtered creatures).
    pub fn anthem(
        source: ObjectId,
        controller: PlayerId,
        filter: ObjectFilter,
        power: i32,
        toughness: i32,
    ) -> Self {
        Self::new(
            source,
            controller,
            EffectTarget::Filter(filter),
            Modification::ModifyPowerToughness { power, toughness },
        )
    }

    /// Create a "gains ability" effect.
    pub fn grant_ability(
        source: ObjectId,
        controller: PlayerId,
        target: ObjectId,
        ability: StaticAbility,
        duration: Until,
    ) -> Self {
        Self::new(
            source,
            controller,
            EffectTarget::Specific(target),
            Modification::AddAbility(ability),
        )
        .until(duration)
    }

    /// Create a control-changing effect.
    pub fn gain_control(
        source: ObjectId,
        controller: PlayerId,
        target: ObjectId,
        new_controller: PlayerId,
    ) -> Self {
        Self::new(
            source,
            controller,
            EffectTarget::Specific(target),
            Modification::ChangeController(new_controller),
        )
    }
}

// =============================================================================
// Characteristic Calculation
// =============================================================================
//
// These functions calculate an object's characteristics after applying all
// continuous effects in the correct layer order.

#[derive(Debug, Clone, Default)]
pub struct RareCharacteristics {
    /// A provisional layer computation that could not fit the native signed
    /// P/T domain. Checked owners reject it before publishing any snapshot.
    pub(crate) numeric_range_error: Option<(&'static str, i128)>,
    pub(crate) numeric_choice_error: Option<&'static str>,
    pub(crate) text_change_error: Option<text_changes::TextChangeDomainError>,
    /// A second current split-card name, cleared when layer 1 replaces names.
    pub alternate_name: Option<String>,
    /// Layer 3 timestamp of the most recent effect that replaced all names.
    pub name_set_timestamp: Option<u64>,
    /// Timestamp at which the object most recently began continuously having
    /// the World supertype. This is tracked through layers so the world-rule
    /// SBA can distinguish printed/copied World from a later granted World
    /// supertype and can detect simultaneous ties.
    pub world_supertype_since: Option<u64>,
    /// Directed substitutions used to reread a spell's announced target specs.
    pub text_changes: Vec<ironsmith_core::TextChange>,
    /// Ability templates that this object is prohibited from having or gaining
    /// while the corresponding layer-6 continuous effects apply.
    pub(crate) ability_gain_prohibitions: Vec<Ability>,
}

impl RareCharacteristics {
    #[inline]
    pub(crate) fn from_split_and_world(
        alternate_name: Option<&str>,
        world_supertype_since: Option<u64>,
    ) -> Option<Box<Self>> {
        if alternate_name.is_none() && world_supertype_since.is_none() {
            return None;
        }
        Some(Box::new(Self {
            alternate_name: alternate_name.map(str::to_string),
            world_supertype_since,
            ..Self::default()
        }))
    }
}

/// Calculated characteristics for an object after applying continuous effects.
#[derive(Debug, Clone)]
pub struct CalculatedCharacteristics {
    // Frozen layer-1 payload shared by calculation snapshots. Mutations must
    // detach with Arc::make_mut; live P/T and controller remain local below.
    pub(crate) copy_values: Option<Arc<CopiableValues>>,
    /// A layer-1 effect supplied these values over the object's own text box.
    pub(crate) has_copy_overlay: bool,
    pub name: SharedStr,
    // Shared with the object when no effect rewrote it.
    pub mana_cost: Option<crate::object::SharedValue<ManaCost>>,
    /// Noncopiable linked-face mana value of the current view. Copy and
    /// face-down layers replace this even if both raw mana costs are absent.
    pub linked_face_mana_value: Option<u32>,
    pub compiled_card_text: Arc<str>,
    /// The printed line each entry of `abilities` reads as (see `Object::ability_labels`).
    pub ability_labels: SharedVec<String>,
    pub power: Option<i32>,
    pub toughness: Option<i32>,
    /// P/T after characteristic-defining and setting effects (7a/7b),
    /// before modifiers, counters, or switching. Not the printed numbers.
    pub base_power: Option<i32>,
    pub base_toughness: Option<i32>,
    pub card_types: SharedVec<CardType>,
    pub subtypes: SharedVec<Subtype>,
    pub supertypes: SharedVec<Supertype>,
    pub colors: ColorSet,
    pub loyalty: Option<u32>,
    /// Copiable printed defense number; current defense counters are separate.
    pub defense: Option<u32>,
    /// Abilities the object has after layers, including conditional rules whose
    /// conditions are currently false. Actual ability-loss effects remove them.
    pub abilities: CalculatedAbilities,
    /// Current layer-derived spell program. Raw object programs and captured
    /// stack abilities remain immutable, separately owned definitions.
    pub spell_effect: Arc<crate::snapshot::SpellProgramState<crate::effect::Effect>>,
    /// Static abilities currently applying (including from effects).
    pub static_abilities: SharedVec<StaticAbility>,
    pub aura_attach_filter: Option<crate::object::AuraAttachmentFilter>,
    pub controller: PlayerId,
    /// Cold/rare characteristics (errors, split alternate names, World timestamps,
    /// text changes, ability gain prohibitions) boxed to keep CalculatedCharacteristics compact.
    pub(crate) rare: Option<Box<RareCharacteristics>>,
}

impl CalculatedCharacteristics {
    #[inline]
    pub(crate) fn rare_mut(&mut self) -> &mut RareCharacteristics {
        self.rare
            .get_or_insert_with(|| Box::new(RareCharacteristics::default()))
    }

    #[inline]
    pub fn alternate_name(&self) -> Option<&str> {
        self.rare
            .as_ref()
            .and_then(|r| r.alternate_name.as_deref())
    }

    #[inline]
    pub fn name_set_timestamp(&self) -> Option<u64> {
        self.rare.as_ref().and_then(|r| r.name_set_timestamp)
    }

    #[inline]
    pub fn world_supertype_since(&self) -> Option<u64> {
        self.rare.as_ref().and_then(|r| r.world_supertype_since)
    }

    #[inline]
    pub fn text_changes(&self) -> &[ironsmith_core::TextChange] {
        self.rare
            .as_ref()
            .map_or(&[], |r| r.text_changes.as_slice())
    }

    #[inline]
    pub(crate) fn text_change_error(&self) -> Option<&text_changes::TextChangeDomainError> {
        self.rare
            .as_ref()
            .and_then(|r| r.text_change_error.as_ref())
    }

    #[inline]
    pub(crate) fn numeric_choice_error(&self) -> Option<&'static str> {
        self.rare.as_ref().and_then(|r| r.numeric_choice_error)
    }

    #[inline]
    pub(crate) fn numeric_range_error(&self) -> Option<(&'static str, i128)> {
        self.rare.as_ref().and_then(|r| r.numeric_range_error)
    }

    #[inline]
    pub(crate) fn ability_gain_prohibitions(&self) -> &[Ability] {
        self.rare
            .as_ref()
            .map_or(&[], |r| r.ability_gain_prohibitions.as_slice())
    }

    #[inline]
    pub(crate) fn set_alternate_name(&mut self, name: Option<String>) {
        if let Some(name) = name {
            self.rare_mut().alternate_name = Some(name);
        } else if let Some(r) = &mut self.rare {
            r.alternate_name = None;
        }
    }

    #[inline]
    pub(crate) fn set_name_set_timestamp(&mut self, timestamp: Option<u64>) {
        if let Some(timestamp) = timestamp {
            self.rare_mut().name_set_timestamp = Some(timestamp);
        } else if let Some(r) = &mut self.rare {
            r.name_set_timestamp = None;
        }
    }

    #[inline]
    pub(crate) fn set_world_supertype_since(&mut self, since: Option<u64>) {
        if let Some(since) = since {
            self.rare_mut().world_supertype_since = Some(since);
        } else if let Some(r) = &mut self.rare {
            r.world_supertype_since = None;
        }
    }

    #[inline]
    pub(crate) fn set_text_change_error(
        &mut self,
        error: Option<text_changes::TextChangeDomainError>,
    ) {
        if let Some(error) = error {
            self.rare_mut().text_change_error = Some(error);
        } else if let Some(r) = &mut self.rare {
            r.text_change_error = None;
        }
    }

    #[inline]
    pub(crate) fn set_numeric_choice_error(&mut self, error: Option<&'static str>) {
        if let Some(error) = error {
            self.rare_mut().numeric_choice_error = Some(error);
        } else if let Some(r) = &mut self.rare {
            r.numeric_choice_error = None;
        }
    }

    #[inline]
    pub(crate) fn set_numeric_range_error(&mut self, error: Option<(&'static str, i128)>) {
        if let Some(error) = error {
            self.rare_mut().numeric_range_error = Some(error);
        } else if let Some(r) = &mut self.rare {
            r.numeric_range_error = None;
        }
    }

    #[inline]
    pub(crate) fn clear_text_changes(&mut self) {
        if let Some(r) = &mut self.rare {
            r.text_changes.clear();
        }
    }

    pub(crate) fn has_casting_ability(&self, object: &Object) -> bool {
        self.abilities.casting_ability_loss.is_none() && self.copy_values.as_ref()
            .map_or_else(|| object.has_intrinsic_casting_ability(), |values| values.has_casting_ability())
    }

    pub(crate) fn validate_numeric_range(
        &self,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        if let Some(error) = self.text_change_error() {
            return Err(crate::static_ability_processor::StaticEffectDiscoveryError::TextChangeDomain(error.clone()));
        }
        if let Some(detail) = self.numeric_choice_error() {
            return Err(crate::static_ability_processor::StaticEffectDiscoveryError::NumericChoiceEvidence{detail});
        }
        if let Some((resource, value)) = self.numeric_range_error() {
            Err(
                crate::static_ability_processor::StaticEffectDiscoveryError::ScalarRange {
                    resource,
                    value,
                },
            )
        } else {
            Ok(())
        }
    }

    pub(crate) fn record_base_pt(&mut self) {
        self.base_power = self.power;
        self.base_toughness = self.toughness;
    }
}

/// CR 208.5: a creature with no defined power or toughness uses zero for
/// it. Applied as layer 7 begins so later P/T effects modify that zero.
fn fill_missing_creature_pt(chars: &mut CalculatedCharacteristics) {
    if chars.card_types.contains(&CardType::Creature) {
        chars.power.get_or_insert(0);
        chars.toughness.get_or_insert(0);
    }
}

/// CR 208.3: a noncreature permanent has no power or toughness, even if it
/// is a card with them printed on it. CR 306.5: loyalty is a characteristic
/// only planeswalkers have.
fn clear_type_dependent_numbers(object: &Object, chars: &mut CalculatedCharacteristics) {
    if object.zone == Zone::Battlefield && !chars.card_types.contains(&CardType::Creature) {
        chars.power = None;
        chars.toughness = None;
    }
    if !chars.card_types.contains(&CardType::Planeswalker) {
        chars.loyalty = None;
    }
}

/// Game quantities saturate: P/T arithmetic is computed exactly in a wide
/// intermediate and clamped to the native signed P/T domain. It never wraps
/// and never records a range error.
fn add_pt_checked(
    value: &mut Option<i32>,
    delta: i128,
    _error: &mut Option<(&'static str, i128)>,
    _axis: &'static str,
) {
    let Some(current) = value else {
        return;
    };
    let exact = i128::from(*current).saturating_add(delta);
    *current = ironsmith_core::quantity::clamp_i32(
        ironsmith_core::quantity::clamp_i64_from_i128(exact),
    );
}

/// Normalize metadata without changing subtype identity or order. A shared
/// identity learned from a newer artifact applies to every derived view.
pub(crate) fn canonicalize_subtype_associations(subtypes:&mut SharedVec<Subtype>,game:&crate::game_state::GameState) {
    let changed=subtypes.iter().any(|subtype|match (*subtype,game.admitted_subtype(*subtype)) {
        (Subtype::Custom(a),Subtype::Custom(b))=>!a.families().eq(b.families()),_=>false,
    });
    if changed {for subtype in subtypes.iter_mut() {*subtype=game.admitted_subtype(*subtype);}}
}
pub(crate) fn merge_characteristic_subtype(subtypes:&mut SharedVec<Subtype>,incoming:Subtype) {
    if let Some(index)=subtypes.iter().position(|prior|*prior==incoming) {
        if let (Subtype::Custom(a),Subtype::Custom(b))=(subtypes[index],incoming) {
            let merged=a.union_associations(b);
            if !a.families().eq(merged.families()) {subtypes[index]=Subtype::Custom(merged);}
        }
    }else{subtypes.push(incoming);}
}

pub(crate) fn merge_characteristic_subtypes_batch(
    subtypes: &mut SharedVec<Subtype>,
    incoming: impl IntoIterator<Item = Subtype>,
) {
    let mut index_by_subtype: rustc_hash::FxHashMap<Subtype, usize> =
        rustc_hash::FxHashMap::with_capacity_and_hasher(subtypes.len(), Default::default());
    for (idx, &st) in subtypes.iter().enumerate() {
        index_by_subtype.entry(st).or_insert(idx);
    }
    for st in incoming {
        if let Some(&index) = index_by_subtype.get(&st) {
            if let (Subtype::Custom(a), Subtype::Custom(b)) = (subtypes[index], st) {
                let merged = a.union_associations(b);
                if !a.families().eq(merged.families()) {
                    subtypes[index] = Subtype::Custom(merged);
                }
            }
        } else {
            let idx = subtypes.len();
            subtypes.push(st);
            index_by_subtype.insert(st, idx);
        }
    }
}

pub(crate) fn set_creature_types_from(
    chars: &mut CalculatedCharacteristics,
    donor_types: &[Subtype],
    retained: &[Subtype],
    game: &crate::game_state::GameState,
) {
    chars.subtypes.retain(|ty| !game.admitted_subtype(*ty).is_creature_type());
    for subtype in donor_types.iter().chain(retained).map(|ty| game.admitted_subtype(*ty)) {
        if subtype.is_creature_type() && card_types_support_subtype(&chars.card_types, subtype) {
            merge_characteristic_subtype(&mut chars.subtypes, subtype);
        }
    }
}

pub(crate) fn card_types_support_subtype(card_types: &[CardType], subtype: Subtype) -> bool {
    (subtype.is_land_subtype() && card_types.contains(&CardType::Land))
        || (subtype.is_creature_type()
            && (card_types.contains(&CardType::Creature)
                || card_types.contains(&CardType::Kindred)))
        || (subtype.is_artifact_subtype() && card_types.contains(&CardType::Artifact))
        || (subtype.is_enchantment_subtype() && card_types.contains(&CardType::Enchantment))
        || (subtype.is_spell_subtype()
            && (card_types.contains(&CardType::Instant) || card_types.contains(&CardType::Sorcery)))
        || (subtype.is_planeswalker_subtype() && card_types.contains(&CardType::Planeswalker))
        || (subtype.is_battle_subtype() && card_types.contains(&CardType::Battle))
        || (subtype.is_planar_subtype() && card_types.contains(&CardType::Plane))
        || (subtype.is_dungeon_subtype() && card_types.contains(&CardType::Dungeon))
}

/// Apply CR 205.1a card-type replacement, including the instant/sorcery
/// exception and removal of subtypes that no longer correspond to a card type.
pub(crate) fn replace_card_types_and_prune_subtypes(
    card_types: &mut SharedVec<CardType>,
    subtypes: &mut SharedVec<Subtype>,
    replacement: &[CardType],
) {
    // CR 205.1b: becoming an "artifact creature" preserves the
    // object's other card types and subtypes, including Aura.
    if replacement.len() == 2 && replacement.contains(&CardType::Artifact)
        && replacement.contains(&CardType::Creature)
    {
        for &ty in replacement {
            if !card_types.contains(&ty) {
                card_types.push(ty);
            }
        }
        return;
    }
    let prior_types = card_types.clone();
    let mut replaced = replacement.to_vec();
    for spell_type in [CardType::Instant, CardType::Sorcery] {
        if prior_types.contains(&spell_type) && !replaced.contains(&spell_type) {
            replaced.push(spell_type);
        }
    }
    *card_types = replaced.into();
    subtypes.retain(|subtype| card_types_support_subtype(card_types, *subtype));
}

/// Losing a card type also removes its subtypes unless a remaining type
/// supports that subtype family (for example, Creature and Kindred).
pub(crate) fn remove_card_types_and_prune_subtypes(
    card_types: &mut SharedVec<CardType>,
    subtypes: &mut SharedVec<Subtype>,
    removed: &[CardType],
) {
    card_types.retain(|card_type| !removed.contains(card_type));
    subtypes.retain(|subtype| card_types_support_subtype(card_types, *subtype));
}

pub(crate) fn replace_card_types_and_prune_subtypes_in_game(card_types:&mut SharedVec<CardType>,subtypes:&mut SharedVec<Subtype>,replacement:&[CardType],game:&crate::game_state::GameState) {
    canonicalize_subtype_associations(subtypes,game);
    replace_card_types_and_prune_subtypes(card_types,subtypes,replacement);
}
pub(crate) fn remove_card_types_and_prune_subtypes_in_game(card_types:&mut SharedVec<CardType>,subtypes:&mut SharedVec<Subtype>,removed:&[CardType],game:&crate::game_state::GameState) {
    canonicalize_subtype_associations(subtypes,game);
    remove_card_types_and_prune_subtypes(card_types,subtypes,removed);
}
pub(crate) fn replace_subtypes_for_set_in_game(subtypes:&mut SharedVec<Subtype>,replacement:&[Subtype],game:&crate::game_state::GameState) {
    canonicalize_subtype_associations(subtypes,game);
    let replacement:Vec<_>=replacement.iter().map(|ty|game.admitted_subtype(*ty)).collect();
    replace_subtypes_for_set(subtypes,&replacement);
}

/// Every subtype family represented in `subtypes`.
pub(crate) fn subtype_families_of(subtypes: &[Subtype]) -> Vec<SubtypeFamily> {
    const FAMILIES: [SubtypeFamily; 8] = [
        SubtypeFamily::Land,
        SubtypeFamily::Creature,
        SubtypeFamily::Artifact,
        SubtypeFamily::Enchantment,
        SubtypeFamily::Spell,
        SubtypeFamily::Planeswalker,
        SubtypeFamily::Battle,
        SubtypeFamily::Planar,
    ];
    FAMILIES
        .into_iter()
        .filter(|family| {
            subtypes
                .iter()
                .any(|subtype| subtype.belongs_to_family(*family))
        })
        .collect()
}

/// Apply a "becomes [subtypes]" effect (CR 205.1a): the new subtypes replace
/// the existing subtypes of the same families and leave every other family
/// untouched. Blood Moon replaces land types but keeps a Saga a Saga;
/// Conspiracy replaces creature types but keeps an Equipment an Equipment.
pub(crate) fn replace_subtypes_for_set(subtypes: &mut SharedVec<Subtype>, replacement: &[Subtype]) {
    let families = subtype_families_of(replacement);
    subtypes.retain(|subtype| {
        !families
            .iter()
            .any(|family| subtype.belongs_to_family(*family))
    });
    for subtype in replacement {
        if !subtypes.contains(subtype) {
            subtypes.push(*subtype);
        }
    }
}

pub(crate) fn replace_subtypes_in_family(
    subtypes: &mut SharedVec<Subtype>,
    replacement: &[Subtype],
    family: SubtypeFamily,
) {
    subtypes.retain(|subtype| !subtype.belongs_to_family(family));
    for subtype in replacement {
        if !subtypes.contains(subtype) {
            subtypes.push(*subtype);
        }
    }
}

fn ability_is_mana_for_object(
    ability: &Ability,
    game: &crate::game_state::GameState,
    object: &Object,
) -> bool {
    let AbilityKind::Activated(activated) = &ability.kind else {
        return false;
    };
    activated.is_runtime_mana_ability(game, object.id, game.controller_of(object))
}

/// The same object id can occur in independent cloned/hypothetical games.
/// A recursive layer snapshot belongs to the game currently being calculated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CharacteristicCalculationKey {
    game: usize,
    object_id: ObjectId,
}

impl CharacteristicCalculationKey {
    fn new(game: &crate::game_state::GameState, object_id: ObjectId) -> Self {
        Self {
            game: std::ptr::from_ref(game) as usize,
            object_id,
        }
    }
}

thread_local! {
    /// Each entry carries the context revision at which its partial
    /// characteristics were last written, which identifies that layer view.
    static IN_PROGRESS_CHARACTERISTIC_CALCULATIONS: RefCell<FxMap<CharacteristicCalculationKey, Vec<(u64, CalculatedCharacteristics)>>> =
        RefCell::new(FxMap::default());
    /// How many objects of each game are in the table above. A whole-board
    /// pass holds hundreds, and "is this game being calculated" is asked by
    /// every read made inside it.
    static IN_PROGRESS_CHARACTERISTIC_GAMES: RefCell<Vec<(usize, usize)>> =
        const { RefCell::new(Vec::new()) };
    static CHARACTERISTIC_CONTEXT_REVISION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn bump_characteristic_context_revision() -> u64 {
    CHARACTERISTIC_CONTEXT_REVISION.with(|revision| {
        let next = revision.get().wrapping_add(1);
        revision.set(next);
        next
    })
}

/// Pass-local memo tables distinguish their game's intermediate layer context
/// from its quiescent state. A different game's calculation does not turn a
/// completed snapshot into an intermediate one. This transient address is
/// never serialized and is kept alive by the guard's immutable game borrow.
pub(crate) fn characteristic_memo_context(game: &crate::game_state::GameState) -> Option<u64> {
    let game = std::ptr::from_ref(game) as usize;
    IN_PROGRESS_CHARACTERISTIC_GAMES.with(|games| {
        games
            .borrow()
            .iter()
            .any(|(address, _)| *address == game)
            .then(|| CHARACTERISTIC_CONTEXT_REVISION.with(std::cell::Cell::get))
    })
}

struct LayerBatchGuard<'game> {
    game_addr: usize,
    keys: Vec<CharacteristicCalculationKey>,
    _game: &'game crate::game_state::GameState,
}

impl<'game> LayerBatchGuard<'game> {
    fn begin(
        game: &'game crate::game_state::GameState,
        order: &[ObjectId],
        chars_by_id: &rustc_hash::FxHashMap<ObjectId, CalculatedCharacteristics>,
    ) -> Self {
        let game_addr = std::ptr::from_ref(game) as usize;
        let stamp = bump_characteristic_context_revision();
        bump_nested_context_epoch();
        let mut keys = Vec::with_capacity(order.len());
        let mut new_distinct = 0usize;
        IN_PROGRESS_CHARACTERISTIC_CALCULATIONS.with(|calculations| {
            let mut calculations = calculations.borrow_mut();
            for &id in order {
                let Some(chars) = chars_by_id.get(&id) else {
                    continue;
                };
                let key = CharacteristicCalculationKey::new(game, id);
                let entries = calculations.entry(key).or_default();
                entries.push((stamp, chars.clone()));
                if entries.len() == 1 {
                    new_distinct += 1;
                }
                keys.push(key);
            }
        });
        if new_distinct > 0 {
            IN_PROGRESS_CHARACTERISTIC_GAMES.with(|games| {
                let mut games = games.borrow_mut();
                match games.iter_mut().find(|(address, _)| *address == game_addr) {
                    Some((_, count)) => *count += new_distinct,
                    None => games.push((game_addr, new_distinct)),
                }
            });
        }
        Self { game_addr, keys, _game: game }
    }

    fn update_batch(
        &self,
        indices: &[usize],
        order: &[ObjectId],
        chars_by_id: &rustc_hash::FxHashMap<ObjectId, CalculatedCharacteristics>,
    ) {
        if indices.is_empty() {
            return;
        }
        IN_PROGRESS_CHARACTERISTIC_CALCULATIONS.with(|calculations| {
            let mut calculations = calculations.borrow_mut();
            let stamp = bump_characteristic_context_revision();
            bump_nested_context_epoch();
            for &idx in indices {
                let key = self.keys[idx];
                if let Some(chars) = chars_by_id.get(&order[idx])
                    && let Some(entry) = calculations
                        .get_mut(&key)
                        .and_then(|entries| entries.last_mut())
                {
                    *entry = (stamp, chars.clone());
                }
            }
        });
    }

    fn update(&self, idx: usize, chars: &CalculatedCharacteristics) {
        let key = self.keys[idx];
        IN_PROGRESS_CHARACTERISTIC_CALCULATIONS.with(|calculations| {
            if let Some(entry) = calculations
                .borrow_mut()
                .get_mut(&key)
                .and_then(|entries| entries.last_mut())
            {
                *entry = (bump_characteristic_context_revision(), chars.clone());
                bump_nested_context_epoch();
            }
        });
    }
}

impl Drop for LayerBatchGuard<'_> {
    fn drop(&mut self) {
        let mut removed_distinct = 0usize;
        IN_PROGRESS_CHARACTERISTIC_CALCULATIONS.with(|calculations| {
            let mut calculations = calculations.borrow_mut();
            for &key in &self.keys {
                let should_remove = if let Some(entries) = calculations.get_mut(&key) {
                    entries.pop();
                    entries.is_empty()
                } else {
                    false
                };
                if should_remove {
                    calculations.remove(&key);
                    removed_distinct += 1;
                }
            }
        });
        if removed_distinct > 0 {
            let game_addr = self.game_addr;
            IN_PROGRESS_CHARACTERISTIC_GAMES.with(|games| {
                let mut games = games.borrow_mut();
                if let Some(index) = games.iter().position(|(address, _)| *address == game_addr) {
                    if games[index].1 <= removed_distinct {
                        games.swap_remove(index);
                    } else {
                        games[index].1 -= removed_distinct;
                    }
                }
            });
        }
    }
}

struct CharacteristicCalculationGuard<'game> {
    key: CharacteristicCalculationKey,
    _game: &'game crate::game_state::GameState,
}

impl<'game> CharacteristicCalculationGuard<'game> {
    fn begin(
        game: &'game crate::game_state::GameState,
        object_id: ObjectId,
        chars: &CalculatedCharacteristics,
    ) -> Self {
        let key = CharacteristicCalculationKey::new(game, object_id);
        let stamp = bump_characteristic_context_revision();
        bump_nested_context_epoch();
        let first_entry = IN_PROGRESS_CHARACTERISTIC_CALCULATIONS.with(|calculations| {
            let mut calculations = calculations.borrow_mut();
            let entries = calculations.entry(key).or_default();
            entries.push((stamp, chars.clone()));
            entries.len() == 1
        });
        // One count per distinct object of this game in the table.
        IN_PROGRESS_CHARACTERISTIC_GAMES.with(|games| {
            if first_entry {
                let mut games = games.borrow_mut();
                match games.iter_mut().find(|(address, _)| *address == key.game) {
                    Some((_, count)) => *count += 1,
                    None => games.push((key.game, 1)),
                }
            }
        });
        Self { key, _game: game }
    }

    fn update(&self, chars: &CalculatedCharacteristics) {
        IN_PROGRESS_CHARACTERISTIC_CALCULATIONS.with(|calculations| {
            if let Some(entry) = calculations
                .borrow_mut()
                .get_mut(&self.key)
                .and_then(|entries| entries.last_mut())
            {
                *entry = (bump_characteristic_context_revision(), chars.clone());
                bump_nested_context_epoch();
            }
        });
    }
}

impl Drop for CharacteristicCalculationGuard<'_> {
    fn drop(&mut self) {
        IN_PROGRESS_CHARACTERISTIC_CALCULATIONS.with(|calculations| {
            let mut calculations = calculations.borrow_mut();
            let should_remove = if let Some(entries) = calculations.get_mut(&self.key) {
                entries.pop();
                entries.is_empty()
            } else {
                false
            };
            if should_remove {
                calculations.remove(&self.key);
                let game_finished = IN_PROGRESS_CHARACTERISTIC_GAMES.with(|games| {
                    let mut games = games.borrow_mut();
                    match games.iter().position(|(address, _)| *address == self.key.game) {
                        Some(position) => {
                            games[position].1 -= 1;
                            if games[position].1 == 0 {
                                games.swap_remove(position);
                                true
                            } else {
                                false
                            }
                        }
                        None => true,
                    }
                });
                debug_assert_eq!(
                    game_finished,
                    !calculations.keys().any(|key| key.game == self.key.game)
                );
                if game_finished {
                    // The outermost calculation for this game is over; the game
                    // may be mutated (or its address reused) from here on.
                    NESTED_EFFECT_REGENERATIONS.with(|memo| {
                        memo.borrow_mut()
                            .retain(|context, _| context.game != self.key.game);
                    });
                    BOARD_CHARACTERISTICS_MEMO.with(|memo| {
                        memo.borrow_mut()
                            .retain(|(game, _, _), _| *game != self.key.game);
                    });
                }
            }
        });
        bump_characteristic_context_revision();
        bump_nested_context_epoch();
    }
}

/// Everything a nested regeneration of the continuous effects can observe
/// besides the (immutably borrowed) game: the layer views of calculations in
/// progress and the condition/duration re-entry guards.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct NestedRegenerationContext {
    game: usize,
    effects_revision: u64,
    epoch: u64,
}

#[derive(Default)]
struct NestedMemoBucket {
    effects: Option<(Arc<Vec<ContinuousEffect>>, bool)>,
    chars: rustc_hash::FxHashMap<ObjectId, (Option<Arc<CalculatedCharacteristics>>, bool)>,
}

thread_local! {
    /// Regenerations performed while this game's characteristics are being
    /// calculated, keyed by their exact context. Counting graveyard card types
    /// (delirium) reads each graveyard card while the state is dirty, and each
    /// read regenerated every effect in the same context. Cleared when the
    /// game's outermost calculation finishes.
    static NESTED_EFFECT_REGENERATIONS: RefCell<rustc_hash::FxHashMap<NestedRegenerationContext, NestedMemoBucket>> =
        RefCell::new(rustc_hash::FxHashMap::default());
    static BOARD_CHARACTERISTICS_MEMO: RefCell<
        rustc_hash::FxHashMap<(usize, u64, u64), rustc_hash::FxHashMap<ObjectId, Arc<CalculatedCharacteristics>>>,
    > = RefCell::new(rustc_hash::FxHashMap::default());
}

pub(crate) fn board_characteristics_memo_get_or_insert(
    game: &crate::game_state::GameState,
    object_id: ObjectId,
    calculate_board: impl FnOnce() -> HashMap<ObjectId, CalculatedCharacteristics>,
) -> Option<Arc<CalculatedCharacteristics>> {
    let address = std::ptr::from_ref(game) as usize;
    let active = IN_PROGRESS_CHARACTERISTIC_GAMES.with(|games| {
        games.borrow().iter().any(|(addr, _)| *addr == address)
    });
    if !active {
        return None;
    }
    let key = (
        address,
        game.effect_store.continuous_effects.revision(),
        PREDICATE_CONTEXT_EPOCH.with(std::cell::Cell::get),
    );
    if let Some(hit) = BOARD_CHARACTERISTICS_MEMO.with(|memo| {
        memo.borrow()
            .get(&key)
            .and_then(|board| board.get(&object_id).cloned())
    }) {
        return Some(hit);
    }
    let board = calculate_board();
    if board.is_empty() {
        return None;
    }
    let requested = board.get(&object_id).cloned().map(Arc::new);
    BOARD_CHARACTERISTICS_MEMO.with(|memo| {
        let mut memo = memo.borrow_mut();
        let entry = memo.entry(key).or_default();
        for (id, chars) in board {
            let val = if id == object_id {
                requested.clone()
            } else {
                Some(Arc::new(chars))
            };
            if let Some(arc) = val {
                entry.entry(id).or_insert(arc);
            }
        }
    });
    requested
}

pub(crate) fn nested_regeneration_context(
    game: &crate::game_state::GameState,
) -> Option<NestedRegenerationContext> {
    let address = std::ptr::from_ref(game) as usize;
    let active = IN_PROGRESS_CHARACTERISTIC_GAMES.with(|games| {
        games.borrow().iter().any(|(addr, _)| *addr == address)
    });
    if !active {
        return None;
    }
    Some(NestedRegenerationContext {
        game: address,
        effects_revision: game.effect_store.continuous_effects.revision(),
        epoch: NESTED_CONTEXT_EPOCH.with(std::cell::Cell::get),
    })
}

/// Regenerate in `context` once; later identical requests reuse the result
/// and re-signal any provisional condition fallback it depended on.
pub(crate) fn regenerate_in_context(
    context: NestedRegenerationContext,
    regenerate: impl FnOnce() -> Vec<ContinuousEffect>,
) -> Arc<Vec<ContinuousEffect>> {
    let cached = NESTED_EFFECT_REGENERATIONS.with(|memo| {
        memo.borrow()
            .get(&context)
            .and_then(|bucket| bucket.effects.as_ref())
            .map(|(effects, provisional)| (Arc::clone(effects), *provisional))
    });
    if let Some((effects, provisional)) = cached {
        if provisional {
            CONDITION_REENTRY_FALLBACKS.with(|count| count.set(count.get().wrapping_add(1)));
        }
        return effects;
    }
    let before = CONDITION_REENTRY_FALLBACKS.with(std::cell::Cell::get);
    let effects = Arc::new(regenerate());
    let provisional = CONDITION_REENTRY_FALLBACKS.with(std::cell::Cell::get) != before;
    NESTED_EFFECT_REGENERATIONS.with(|memo| {
        memo.borrow_mut()
            .entry(context)
            .or_default()
            .effects = Some((Arc::clone(&effects), provisional));
    });
    effects
}

/// The same memo for one object's characteristics computed from the
/// regenerated effects of `context`.
pub(crate) fn characteristics_in_context(
    context: NestedRegenerationContext,
    object_id: ObjectId,
    calculate: impl FnOnce() -> Option<CalculatedCharacteristics>,
) -> Option<Arc<CalculatedCharacteristics>> {
    let cached = NESTED_EFFECT_REGENERATIONS.with(|memo| {
        memo.borrow()
            .get(&context)
            .and_then(|bucket| bucket.chars.get(&object_id))
            .map(|(chars, provisional)| (chars.clone(), *provisional))
    });
    if let Some((chars, provisional)) = cached {
        if provisional {
            CONDITION_REENTRY_FALLBACKS.with(|count| count.set(count.get().wrapping_add(1)));
        }
        return chars;
    }
    let before = CONDITION_REENTRY_FALLBACKS.with(std::cell::Cell::get);
    let chars = calculate().map(Arc::new);
    let provisional = CONDITION_REENTRY_FALLBACKS.with(std::cell::Cell::get) != before;
    NESTED_EFFECT_REGENERATIONS.with(|memo| {
        memo.borrow_mut()
            .entry(context)
            .or_default()
            .chars
            .insert(object_id, (chars.clone(), provisional));
    });
    chars
}

/// `characteristics_in_context` for a permanent. One board pass answers every
/// permanent in it, so the pass's results are all memoized: a count over the
/// battlefield ("another Dwarf you control") costs one pass, not one each.
pub(crate) fn board_characteristics_in_context(
    context: NestedRegenerationContext,
    object_id: ObjectId,
    calculate_board: impl FnOnce() -> HashMap<ObjectId, CalculatedCharacteristics>,
) -> Option<Arc<CalculatedCharacteristics>> {
    let cached = NESTED_EFFECT_REGENERATIONS.with(|memo| {
        memo.borrow()
            .get(&context)
            .and_then(|bucket| bucket.chars.get(&object_id))
            .map(|(chars, provisional)| (chars.clone(), *provisional))
    });
    if let Some((chars, provisional)) = cached {
        if provisional {
            CONDITION_REENTRY_FALLBACKS.with(|count| count.set(count.get().wrapping_add(1)));
        }
        return chars;
    }
    let before = CONDITION_REENTRY_FALLBACKS.with(std::cell::Cell::get);
    let board = calculate_board();
    let provisional = CONDITION_REENTRY_FALLBACKS.with(std::cell::Cell::get) != before;
    let requested = board.get(&object_id).cloned().map(Arc::new);
    NESTED_EFFECT_REGENERATIONS.with(|memo| {
        let mut memo = memo.borrow_mut();
        let bucket = memo.entry(context).or_default();
        for (id, chars) in board {
            let chars = if id == object_id {
                requested.clone()
            } else {
                Some(Arc::new(chars))
            };
            bucket.chars.insert(id, (chars, provisional));
        }
    });
    requested
}

/// Recursive snapshots may be returned to their own calculation, but cannot
/// be published into its final cache or read by a different game snapshot.
pub(crate) fn characteristics_calculation_in_progress(
    game: &crate::game_state::GameState,
    object_id: ObjectId,
) -> bool {
    let key = CharacteristicCalculationKey::new(game, object_id);
    IN_PROGRESS_CHARACTERISTIC_CALCULATIONS.with(|calculations| {
        calculations
            .borrow()
            .get(&key)
            .is_some_and(|entries| !entries.is_empty())
    })
}

/// Read the controller of the innermost layer frame without copying
/// the rest of the partial characteristics.
pub(crate) fn in_progress_controller(
    game: &crate::game_state::GameState,
    object_id: ObjectId,
) -> Option<PlayerId> {
    let key = CharacteristicCalculationKey::new(game, object_id);
    IN_PROGRESS_CHARACTERISTIC_CALCULATIONS.with(|calculations| {
        calculations.borrow().get(&key)?.last().map(|(_, chars)| chars.controller)
    })
}

pub(crate) fn with_in_progress_characteristics<R>(
    game: &crate::game_state::GameState,
    object_id: ObjectId,
    f: impl FnOnce(&CalculatedCharacteristics) -> R,
) -> Option<R> {
    let key = CharacteristicCalculationKey::new(game, object_id);
    IN_PROGRESS_CHARACTERISTIC_CALCULATIONS.with(|calculations| {
        calculations
            .borrow()
            .get(&key)
            .and_then(|entries| entries.last().map(|(_, chars)| f(chars)))
    })
}

pub(crate) fn in_progress_characteristics(
    game: &crate::game_state::GameState,
    object_id: ObjectId,
) -> Option<CalculatedCharacteristics> {
    let key = CharacteristicCalculationKey::new(game, object_id);
    IN_PROGRESS_CHARACTERISTIC_CALCULATIONS.with(|calculations| {
        calculations
            .borrow()
            .get(&key)
            .and_then(|entries| entries.last().map(|(_, chars)| chars.clone()))
    })
}

/// Preserve occurrence identities for printed, registered and level abilities
/// when no continuous ability modification requires a layered lookup.
pub(crate) fn unmodified_ability_occurrences(
    object: &Object,
    current_turn: u32,
) -> CalculatedAbilities {
    let mut chars = initial_characteristics(object, current_turn, None);
    add_intrinsic_abilities(&mut chars);
    apply_level_granted_abilities(object, &mut chars);
    chars.abilities
}

fn initial_characteristics(object: &Object, current_turn: u32, game: Option<&crate::game_state::GameState>) -> CalculatedCharacteristics {
    let mut chars = initial_text_box_characteristics(object, game);
    add_temporary_static_ability_grants(object, &mut chars, current_turn);
    chars
}

fn initial_text_box_characteristics(object: &Object, game: Option<&crate::game_state::GameState>) -> CalculatedCharacteristics {
    let mut chars = if let Some(component) = game.and_then(|game| game.merged_permanent(object.stable_id))
        .and_then(|state| state.components.iter().find(|component| component.object.stable_id == object.stable_id))
    {
        let mut base = component.object.clone();
        base.id = object.id;
        base.initial_controller = object.initial_controller;
        let mut chars = initial_unmerged_text_box_characteristics(&base, game);
        if component.face_down {
            chars.abilities.clear();
            chars.static_abilities = Vec::new().into();
            if let Some(values)=chars.copy_values.as_mut() {
                let values=Arc::make_mut(values);
                values.has_additional_casting_cost = false;
                values.alternative_casts.clear();
                values.optional_costs.clear();
            }
        }
        chars
    } else {
        initial_unmerged_text_box_characteristics(object, game)
    };
    if let Some(game)=game {
        chars.controller=game.initial_controller_with_control_prohibitions(object.id,chars.controller);
    }
    chars
}

fn initial_unmerged_text_box_characteristics(object: &Object, game: Option<&crate::game_state::GameState>) -> CalculatedCharacteristics {
    if let Some(chars) = game.and_then(|game| game.characteristicless_face_down_characteristics(object.id)) {
        return chars;
    }
    // The object stores the face-down overlay directly for action/zone handling.
    // Layer calculation must nevertheless begin with its underlying copiable
    // values so that copy effects apply in 1a before face-down status in 1b.
    let restored = object.face_down_cast_state.is_some().then(|| {
        let mut restored = object.clone();
        restored.end_face_down_cast_overlay();
        restored
    });
    let mut chars = match (game, restored.as_ref()) {
        (game, None) => shared_object_text_box_characteristics(object, game),
        (_, Some(restored)) => object_text_box_characteristics(restored),
    };
    let object = restored.as_ref().unwrap_or(object);
    if let Some(game) = game {
        let base = chars.copy_values.take().expect("the object-only step always fills copy values");
        chars.copy_values = Some(CopiableValues::shared_with_linked_face(&base, object, game));
        canonicalize_subtype_associations(&mut chars.subtypes, game);
    }
    chars
}

thread_local! {
    /// `object_text_box_characteristics` of objects held by a game, by the
    /// address of the shared allocation. The weak handle keeps that address
    /// from being reused and makes every mutation of the object move it to a
    /// new allocation first (`Arc::make_mut` with a weak handle outstanding),
    /// so an entry always describes the object found at its address.
    static OBJECT_TEXT_BOX_CHARACTERISTICS: std::cell::RefCell<
        FxMap<usize, (std::sync::Weak<Object>, CalculatedCharacteristics)>,
    > = std::cell::RefCell::new(FxMap::default());
}

const OBJECT_TEXT_BOX_MEMO_LIMIT: usize = 8192;

thread_local! {
    /// Whether an object's printed ability list holds a static ability, by
    /// shared allocation as `OBJECT_TEXT_BOX_CHARACTERISTICS`.
    static OBJECT_PRINTED_STATIC: std::cell::RefCell<FxMap<usize, (std::sync::Weak<Object>, bool)>> =
        std::cell::RefCell::new(FxMap::default());
    /// Whether an object's printed ability list holds a static ability that
    /// can generate a replacement effect (or an intrinsic stack-exit rider /
    /// optional text plan ability), by shared allocation.
    static OBJECT_PRINTED_REPLACEMENT: std::cell::RefCell<FxMap<usize, (std::sync::Weak<Object>, bool)>> =
        std::cell::RefCell::new(FxMap::default());
}

/// Whether the ability list an untouched card has (`unmodified_ability_occurrences`)
/// holds a static ability that functions in the card's zone, or the one
/// that selects optional text fragments. `object` must have no temporary
/// grants, which makes that list independent of the turn.
fn printed_abilities_include_static(object: &Object) -> bool {
    unmodified_ability_occurrences(object, 0).iter().any(|ability| {
        matches!(ability.kind, AbilityKind::Static(_))
            && (ability.functions_in(&object.zone)
                || optional_text_fragments::is_plan_ability(ability))
    })
}

fn printed_abilities_include_replacement(object: &Object) -> bool {
    unmodified_ability_occurrences(object, 0).iter().any(|ability| match &ability.kind {
        AbilityKind::Static(sa) => {
            (ability.functions_in(&object.zone)
                || optional_text_fragments::is_plan_ability(ability))
                && (optional_text_fragments::is_plan_ability(ability)
                    || crate::game_state::GameState::static_ability_can_replace(
                        sa,
                        object.id,
                        object.initial_controller,
                    ))
        }
        _ => false,
    })
}

pub(crate) fn shared_printed_abilities_include_replacement(
    object: &Object,
    game: &crate::game_state::GameState,
) -> bool {
    if object.temporary_static_ability_grants.is_empty()
        && object.aura_attach_filter.is_none()
        && object.split_combined_active().is_none()
        && !object.subtypes.contains(&Subtype::Saga)
        && !object.card_types.contains(&CardType::Planeswalker)
        && !object.card_types.contains(&CardType::Battle)
        && !object
            .abilities
            .iter()
            .any(|ability| matches!(ability.kind, AbilityKind::Static(_)))
    {
        return false;
    }
    let address = object as *const Object;
    let held = OBJECT_PRINTED_REPLACEMENT.with(|memo| {
        memo.borrow()
            .get(&(address as usize))
            .filter(|(handle, _)| std::ptr::eq(handle.as_ptr(), address))
            .map(|(_, answer)| *answer)
    });
    if let Some(answer) = held {
        return answer;
    }
    let answer = printed_abilities_include_replacement(object);
    if let Some(shared) = game.objects_map().get(&object.id)
        && std::ptr::eq(Arc::as_ptr(shared), address)
    {
        OBJECT_PRINTED_REPLACEMENT.with(|memo| {
            let mut memo = memo.borrow_mut();
            if memo.len() >= OBJECT_TEXT_BOX_MEMO_LIMIT {
                memo.clear();
            }
            memo.insert(address as usize, (Arc::downgrade(shared), answer));
        });
    }
    answer
}

pub(crate) fn shared_printed_abilities_include_static(
    object: &Object,
    game: &crate::game_state::GameState,
) -> bool {
    // A basic land can acquire mana activations, but those are never
    // statics. Keep the full materialization for extra text, level grants,
    // intrinsic starting counters and static color variants.
    if object.temporary_static_ability_grants.is_empty()
        && object.aura_attach_filter.is_none()
        && object.split_combined_active().is_none()
        && !object.subtypes.contains(&Subtype::Saga)
        && !object.card_types.contains(&CardType::Planeswalker)
        && !object.card_types.contains(&CardType::Battle)
        && !object.abilities.iter().any(|ability| matches!(ability.kind, AbilityKind::Static(_)))
    {
        #[cfg(feature = "paranoid-invariants")]
        assert!(!printed_abilities_include_static(object));
        return false;
    }
    let address = object as *const Object;
    let held = OBJECT_PRINTED_STATIC.with(|memo| {
        memo.borrow()
            .get(&(address as usize))
            .filter(|(handle, _)| std::ptr::eq(handle.as_ptr(), address))
            .map(|(_, answer)| *answer)
    });
    if let Some(answer) = held {
        #[cfg(feature = "paranoid-invariants")]
        assert_eq!(answer, printed_abilities_include_static(object));
        return answer;
    }
    let answer = printed_abilities_include_static(object);
    if let Some(shared) = game.objects_map().get(&object.id)
        && std::ptr::eq(Arc::as_ptr(shared), address)
    {
        OBJECT_PRINTED_STATIC.with(|memo| {
            let mut memo = memo.borrow_mut();
            if memo.len() >= OBJECT_TEXT_BOX_MEMO_LIMIT {
                memo.clear();
            }
            memo.insert(address as usize, (Arc::downgrade(shared), answer));
        });
    }
    answer
}

thread_local! {
    /// An object's printed ability list, by shared allocation as
    /// `OBJECT_TEXT_BOX_CHARACTERISTICS`.
    static OBJECT_PRINTED_ABILITIES: std::cell::RefCell<
        FxMap<usize, (std::sync::Weak<Object>, Arc<Vec<crate::ability::Ability>>)>,
    > = std::cell::RefCell::new(FxMap::default());
}

/// `unmodified_ability_occurrences(object, current_turn).shared()`. An object
/// with no temporary grants has the same list on every turn, and then the
/// list is shared between every reader of that object.
pub(crate) fn shared_printed_abilities(
    object: &Object,
    current_turn: u32,
    game: &crate::game_state::GameState,
) -> Arc<Vec<crate::ability::Ability>> {
    if object.temporary_static_ability_grants.iter().next().is_some() {
        return unmodified_ability_occurrences(object, current_turn).shared();
    }
    let address = object as *const Object;
    let held = OBJECT_PRINTED_ABILITIES.with(|memo| {
        memo.borrow()
            .get(&(address as usize))
            .filter(|(handle, _)| std::ptr::eq(handle.as_ptr(), address))
            .map(|(_, abilities)| Arc::clone(abilities))
    });
    if let Some(abilities) = held {
        #[cfg(feature = "paranoid-invariants")]
        assert!(*abilities == *unmodified_ability_occurrences(object, current_turn).shared());
        return abilities;
    }
    let abilities = unmodified_ability_occurrences(object, 0).shared();
    if let Some(shared) = game.objects_map().get(&object.id)
        && std::ptr::eq(Arc::as_ptr(shared), address)
    {
        OBJECT_PRINTED_ABILITIES.with(|memo| {
            let mut memo = memo.borrow_mut();
            if memo.len() >= OBJECT_TEXT_BOX_MEMO_LIMIT {
                memo.clear();
            }
            memo.insert(address as usize, (Arc::downgrade(shared), Arc::clone(&abilities)));
        });
    }
    abilities
}

/// A card in a hidden zone or graveyard whose current ability list is its
/// printed one: nothing of its own (face-down state, ability counters, live
/// temporary grants) and no continuous effect can change it.
pub(crate) fn hidden_card_keeps_printed_abilities(
    game: &crate::game_state::GameState,
    object: &Object,
    effects: &[ContinuousEffect],
) -> bool {
    if !matches!(object.zone, Zone::Library | Zone::Hand | Zone::Graveyard)
        || object.face_down_cast_state.is_some()
        || game.is_face_down(object.id)
        || object.counters.has_ability_occurrences()
    {
        return false;
    }
    let current_turn = game.turn.turn_number;
    if object
        .temporary_static_ability_grants
        .iter()
        .any(|grant| !grant.is_expired(current_turn))
        || game.characteristicless_face_down_characteristics(object.id).is_some()
    {
        return false;
    }
    let objects = game.objects_map();
    effects
        .iter()
        .all(|effect| effect_target_definitely_excludes_object(effect, object, objects))
}

/// A card in a library, hand or graveyard that the layer system leaves
/// exactly as printed and that has no static ability functioning there.
///
/// No effect applies to it: `effect_target_definitely_excludes_object` is the
/// first test of `effect_applies_to_direct`, and an effect group starts only
/// for an object one of its effects applied to. With no counters, no
/// temporary grants and no face-down status, the steps that remain add only
/// intrinsic and level abilities, so its ability list is the printed one.
/// Without the static ability that selects optional text fragments, and
/// without counters to change its printed power and toughness, its
/// characteristics carry no error. A static ability that does not function
/// in its zone generates nothing, so it is the source of no replacement
/// effect.
pub(crate) fn is_inert_hidden_card(
    game: &crate::game_state::GameState,
    object: &Object,
    effects: &[ContinuousEffect],
) -> bool {
    matches!(object.zone, Zone::Library | Zone::Hand | Zone::Graveyard)
        && object.face_down_cast_state.is_none()
        && object.counters.counts().is_empty()
        && !object.counters.has_ability_occurrences()
        && object.temporary_static_ability_grants.iter().next().is_none()
        && !game.is_face_down(object.id)
        && ((object.zone != Zone::Hand && game.conspiracy.is_none())
            || game.characteristicless_face_down_characteristics(object.id).is_none())
        && !shared_printed_abilities_include_static(object, game)
        && {
            let objects = game.objects_map();
            effects
                .iter()
                .all(|effect| effect_target_definitely_excludes_object(effect, object, objects))
        }
}

/// `object_text_box_characteristics`, from the memo when `object` is one a
/// game holds. A lookup needs only the address; recording an entry needs the
/// game that holds the object.
fn shared_object_text_box_characteristics(
    object: &Object,
    game: Option<&crate::game_state::GameState>,
) -> CalculatedCharacteristics {
    let address = object as *const Object;
    let held = OBJECT_TEXT_BOX_CHARACTERISTICS.with(|memo| {
        memo.borrow()
            .get(&(address as usize))
            .filter(|(handle, _)| std::ptr::eq(handle.as_ptr(), address))
            .map(|(_, chars)| chars.clone())
    });
    if let Some(chars) = held {
        #[cfg(feature = "paranoid-invariants")]
        assert_eq!(
            format!("{chars:?}"),
            format!("{:?}", object_text_box_characteristics(object)),
            "stale object-only characteristics for {:?}",
            object.id,
        );
        return chars;
    }
    let chars = object_text_box_characteristics(object);
    if let Some(shared) = game.and_then(|game| game.objects_map().get(&object.id))
        && std::ptr::eq(Arc::as_ptr(shared), address)
    {
        OBJECT_TEXT_BOX_CHARACTERISTICS.with(|memo| {
            let mut memo = memo.borrow_mut();
            if memo.len() >= OBJECT_TEXT_BOX_MEMO_LIMIT {
                memo.clear();
            }
            memo.insert(address as usize, (Arc::downgrade(shared), chars.clone()));
        });
    }
    chars
}

/// The part of an object's starting characteristics that depends on the
/// object alone. It takes no game, so nothing else can reach its result.
fn object_text_box_characteristics(object: &Object) -> CalculatedCharacteristics {
    // CR 709.4: outside the stack and battlefield a split card starts from
    // both halves' combined types (colors() already combines them).
    let split_combined = object.split_combined_active();
    let abilities = object.materialized_text_box_abilities();
    let supertypes = split_combined.map_or_else(
        || object.supertypes.clone(),
        |combined| combined.supertypes.clone(),
    );
    let copy_values = Arc::new(CopiableValues::from_object(object));
    let (power, toughness) = (copy_values.power, copy_values.toughness);
    let mut chars = CalculatedCharacteristics {
        copy_values: Some(copy_values),
        has_copy_overlay: false,
        name: object.name.clone(),
        mana_cost: object
            .split_combined_mana_cost()
            .map(Into::into)
            .or_else(|| object.mana_cost.clone()),
        linked_face_mana_value: object.linked_face_mana_value(),
        compiled_card_text: split_combined.map_or_else(|| object.compiled_card_text.clone(), |combined| format!("{}\n{}", object.compiled_card_text, combined.other_half_compiled_text).into()),
        ability_labels: split_combined.map_or_else(|| object.ability_labels.clone(), |combined| object.ability_labels.iter().chain(combined.other_half_ability_labels.iter()).cloned().collect()),
        base_power: power,
        base_toughness: toughness,
        power,
        toughness,
        card_types: split_combined.map_or_else(
            || object.card_types.clone(),
            |combined| combined.card_types.clone(),
        ),
        subtypes: split_combined.map_or_else(
            || object.subtypes.clone(),
            |combined| combined.subtypes.clone(),
        ),
        supertypes,
        colors: split_combined.map_or_else(|| object.copiable_colors(), |combined| object.copiable_colors().union(combined.other_half_colors)),
        loyalty: object.base_loyalty,
        defense: object.base_defense,
        abilities: abilities.clone().into(),
        spell_effect: Arc::new(crate::snapshot::SpellProgramState::from_option(object.spell_effect_owned())),
        static_abilities: extract_static_abilities(&abilities).into(),
        aura_attach_filter: object.aura_attach_filter_owned(),
        controller: object.initial_controller,
        rare: RareCharacteristics::from_split_and_world(
            object.split_other_half_name(),
            None,
        ),
    };
    if chars.supertypes.contains(&Supertype::World) {
        chars.set_world_supertype_since(Some(0));
    }
    chars.abilities.bind_host(object.id);
    chars.record_base_pt();
    chars
}

/// Older definitions store their printed enchant ability in attachment metadata.
/// Materialize it in the ability list before applying layers, so normal ability
/// gain/loss and copy effects operate on the same representation.
fn install_enchant_metadata(chars: &mut CalculatedCharacteristics) {
    if let Some(filter) = chars.aura_attach_filter.clone()
        && !chars.abilities.iter().any(|ability| matches!(
            &ability.kind, AbilityKind::Static(ability) if ability.enchant_filter() == Some(&filter)
        ))
    {
        push_static_ability_once(chars, StaticAbility::enchant(filter));
    }
}

fn replace_enchant_metadata(
    chars: &mut CalculatedCharacteristics,
    metadata: &crate::object::AuraAttachmentMetadata,
) {
    chars.abilities.retain(|ability| {
        !matches!(
            &ability.kind, AbilityKind::Static(ability) if ability.enchant_filter().is_some()
        )
    });
    chars
        .static_abilities
        .retain(|ability| ability.enchant_filter().is_none());
    chars.aura_attach_filter = Some(metadata.to_owned_value());
    push_static_ability_once(chars, metadata.enchant_ability());
}

fn refresh_active_static_abilities(
    chars: &mut CalculatedCharacteristics,
    game: &crate::game_state::GameState,
    source: ObjectId,
) {
    // A false condition disables the effect, not the rule that creates it.
    // Preserve the layered ability list for rules text and ability identity;
    // only the active static cache is filtered by the current condition.
    // Rebuild the static cache from this calculation's surviving ability list.
    // Direct continuous restrictions are installed in both representations
    // by `push_static_ability_once`; retaining a prior cache entry here loses
    // its originating effect duration (for example, EOT unblockability).
    //
    // CR 113.6: off the battlefield and stack, a conditional static ability
    // that does not function in this zone grants nothing, so its condition is
    // not asked. Asking it was the cost multiplier: a graveyard Dragon's Rage
    // Channeler's delirium counts graveyard card types, which computes every
    // other graveyard card, each of which asked its own delirium again.
    // A permanent's conditional static on the stack is equally dormant unless
    // it is one of the abilities that functions there (CR 113.6, 721.2: a
    // Spacecraft spell's station rows grant nothing).
    chars.static_abilities = active_static_abilities(&chars.abilities, game, source).into();
    chars.aura_attach_filter = chars
        .static_abilities
        .iter()
        .find_map(|ability| ability.enchant_filter().cloned());
}

/// The active static abilities of `source` given its final ability list (see
/// `refresh_active_static_abilities`).
pub(crate) fn active_static_abilities(
    abilities: &[Ability],
    game: &crate::game_state::GameState,
    source: ObjectId,
) -> Vec<StaticAbility> {
    abilities
        .iter()
        .zip(static_activity_mask(abilities, game, source))
        .filter(|(_, active)| *active)
        .filter_map(|(ability, _)| match &ability.kind {
            AbilityKind::Static(static_ability) => Some(static_ability.clone()),
            _ => None,
        })
        .collect()
}

/// For each ability, whether it is a static ability `active_static_abilities`
/// keeps. This is the only part of an effect-free result that reads the game
/// beyond the object itself, so a reused result must match it.
pub(crate) fn static_activity_mask<'a>(
    abilities: &'a [Ability],
    game: &'a crate::game_state::GameState,
    source: ObjectId,
) -> impl Iterator<Item = bool> + 'a {
    let dormant_zone = game
        .object(source)
        .map(|object| object.zone)
        .filter(|zone| !matches!(zone, Zone::Battlefield));
    abilities
        .iter()
        .map(move |ability| match &ability.kind {
            AbilityKind::Static(static_ability) => {
                if let Some(zone) = dormant_zone
                    && !ability.functions_in(&zone)
                    && static_ability_has_condition(static_ability)
                {
                    return false;
                }
                static_ability.is_active(game, source)
            }
            _ => false,
        })
}

pub(crate) fn static_ability_has_condition(ability: &StaticAbility) -> bool {
    ability.granted_inline_condition().is_some()
        // An anthem keeps its "as long as" on the ability itself (a graveyard
        // Wildfire Wickerfolk's delirium).
        || ability.has_own_activity_condition()
        || ability.compiled_model().is_some_and(|model| {
            matches!(
                model.payload,
                ironsmith_core::StaticAbilityPayload::Conditional { .. }
            )
        })
}

fn apply_copy_effect_exceptions(
    chars: &mut CalculatedCharacteristics,
    name_override: &Option<String>,
    name_override_surface: &Option<SourceReferenceSurface>,
    add_supertypes: &[Supertype],
) {
    if let Some(name) = name_override_surface
        .as_ref()
        .map(SourceReferenceSurface::display_text)
        .or_else(|| name_override.clone())
    {
        chars.name = name.clone().into();
        chars.set_alternate_name(None);
    }
    for supertype in add_supertypes {
        if !chars.supertypes.contains(supertype) {
            chars.supertypes.push(*supertype);
        }
    }
}

fn replace_rules_text_abilities(
    chars: &mut CalculatedCharacteristics,
    abilities: Vec<Ability>,
    origin: Option<AbilityEffectOrigin>,
    preserve_source_abilities: bool,
) {
    let previous = chars.abilities.clone();
    chars.abilities.replace_with_origin(abilities, origin);
    for (index, ability) in previous.iter().enumerate() {
        let old_origin = previous.origin(index).expect("paired ability occurrence");
        let independent = old_origin.is_independent_early_grant();
        // Equal text from distinct acquisitions is still a distinct ability.
        // Preserve the occurrence, including its linked choice, unless that
        // exact occurrence is already present in the replacement text box.
        let already_present = chars.abilities.iter().enumerate()
            .any(|(slot, _)| chars.abilities.origin(slot) == Some(old_origin));
        if (independent || preserve_source_abilities) && !already_present {
            chars
                .abilities
                .push_with_origin(ability.clone(), old_origin.clone());
        }
    }
}

fn selected_copy_face(values: &CopiableValues, flipped: bool) -> &CopiableValues {
    if flipped && values.copy_face_layout == crate::card::LinkedFaceLayout::Flip {
        values.other_copy_face.as_deref().unwrap_or(values)
    } else { values }
}

fn copy_characteristics_from_copiable_values(
    values: &CopiableValues,
    chars: &mut CalculatedCharacteristics,
    preserve_source_abilities: bool,
    name_override: &Option<String>,
    name_override_surface: &Option<SourceReferenceSurface>,
    add_supertypes: &[Supertype],
    origin: Option<AbilityEffectOrigin>,
) {
    let retained_dependencies=preserve_source_abilities.then(||chars.copy_values.as_ref().and_then(|values|values.definition_dependencies.clone())).flatten();
    let mut retained_values=values.clone();
    if let Some(dependencies)=retained_dependencies {
        if let Some(packet)=&mut retained_values.definition_dependencies{packet.include(&dependencies);}else{retained_values.definition_dependencies=Some(dependencies);}
    }
    chars.has_copy_overlay = origin.is_some();
    chars.copy_values = Some(Arc::new(retained_values));
    chars.name = values.name.clone().into();
    chars.set_alternate_name(None);
    chars.mana_cost = values.mana_cost.clone().map(Into::into);
    chars.linked_face_mana_value = None;
    chars.compiled_card_text = values.compiled_card_text.clone().into();
    chars.spell_effect = Arc::new(values.spell_effect.clone());
    chars.clear_text_changes();
    chars.ability_labels = values.ability_labels.clone().into();
    chars.power = values.power;
    chars.toughness = values.toughness;
    chars.card_types = values.card_types.clone().into();
    chars.subtypes = values.subtypes.clone().into();
    chars.supertypes = values.supertypes.clone().into();
    chars.colors = values.colors;
    chars.loyalty = values.loyalty;
    chars.defense = values.defense;
    replace_rules_text_abilities(
        chars,
        values.abilities.as_ref().clone(),
        origin,
        preserve_source_abilities,
    );
    chars.aura_attach_filter = values.aura_attach_filter.clone();
    install_enchant_metadata(chars);

    apply_copy_effect_exceptions(chars, name_override, name_override_surface, add_supertypes);
    chars.static_abilities = extract_static_abilities(&chars.abilities).into();
}

/// Apply the face-down characteristics in layer 1b, after all copy effects.
fn apply_face_down_layer(object: &Object, chars: &mut CalculatedCharacteristics) {
    let Some(state) = object.face_down_cast_state.as_ref() else {
        return;
    };
    if let Some(values) = &state.custom_copiable_values {
        copy_characteristics_from_copiable_values(values, chars, false, &None, &None, &[], None);
        return;
    }
    let disguise_ward = state.disguise_ward;
    let mut overlay = object.clone();
    overlay.end_face_down_cast_overlay();
    overlay.apply_face_down_cast_overlay_with_disguise_ward(disguise_ward);
    let values = CopiableValues::from_object(&overlay);
    copy_characteristics_from_copiable_values(&values, chars, false, &None, &None, &[], None);
}

/// CR 709.5: "As long as this permanent doesn't have the 'left/right half
/// unlocked' designation, it doesn't have the name, mana cost, or rules text
/// of that half." A Room that entered with neither door unlocked (CR 709.5d)
/// has neither half's name, mana cost or rules text.
fn apply_room_no_unlocked_door_layer(
    object: &Object,
    chars: &mut CalculatedCharacteristics,
    game: &crate::game_state::GameState,
) {
    if object.zone != Zone::Battlefield || object.face_down_cast_state.is_some() {
        return;
    }
    if chars.has_copy_overlay {
        if let Some(values) = chars.copy_values.clone().filter(|v| copied_values_are_room(v)) {
            apply_copied_room_door_layer(object, chars, game, &values);
        }
    } else if game.room_has_no_unlocked_door(object.id) {
        clear_locked_room_text(chars);
    }
}

/// Copiable values that make their holder a Room with two doors (CR 709.5).
pub(crate) fn copied_values_are_room(values: &CopiableValues) -> bool {
    values.copy_face_layout == crate::card::LinkedFaceLayout::Split
        && values.other_copy_face.as_deref().is_some_and(|other| {
            values.subtypes.contains(&crate::types::Subtype::Room)
                || other.subtypes.contains(&crate::types::Subtype::Room)
        })
}

/// One half's own name from a copied half's (possibly "A // B") name.
pub(crate) fn room_half_name(name: &str) -> &str {
    name.split(" // ").next().unwrap_or(name).trim()
}

/// The copy supplies the two printed halves. The recipient supplies the
/// left and right unlocked designations (CR 709.5c).
fn apply_copied_room_door_layer(
    object: &Object,
    chars: &mut CalculatedCharacteristics,
    game: &crate::game_state::GameState,
    envelope: &CopiableValues,
) {
    let Some(second) = envelope.other_copy_face.as_deref() else {
        return;
    };
    let origin = chars.abilities.current_effect_origin();
    let first_name = room_half_name(&envelope.name);
    let second_name = room_half_name(&second.name);
    let (left, right) = game.copied_room_unlocked_halves(object.id);
    let unlocked = if envelope.room_half_is_right {
        (right, left)
    } else {
        (left, right)
    };
    match unlocked {
        (false, false) => clear_locked_room_text(chars),
        (true, false) => {
            chars.name = first_name.into();
            chars.set_alternate_name(None);
        }
        (false, true) => {
            chars.name = second_name.into();
            chars.set_alternate_name(None);
            chars.mana_cost = second.mana_cost.clone().map(Into::into);
            chars.linked_face_mana_value = None;
            chars.colors = second.colors;
            chars.compiled_card_text = second.compiled_card_text.clone().into();
            chars.ability_labels = second.ability_labels.clone().into();
            replace_rules_text_abilities(chars, second.abilities.as_ref().clone(), origin, false);
            chars.static_abilities = extract_static_abilities(&chars.abilities).into();
        }
        (true, true) => {
            // Preserve printed left/right order regardless of which half the
            // donor was showing when its copiable values were captured.
            let (left, right) = if envelope.room_half_is_right {
                (second, envelope)
            } else {
                (envelope, second)
            };
            chars.name = format!(
                "{} // {}",
                room_half_name(&left.name),
                room_half_name(&right.name)
            )
            .into();
            chars.set_alternate_name(None);
            let pips = left
                .mana_cost
                .iter()
                .chain(right.mana_cost.iter())
                .flat_map(|cost| cost.pips().iter().cloned())
                .collect::<Vec<_>>();
            chars.mana_cost = (!pips.is_empty()).then(|| ManaCost::from_pips(pips).into());
            chars.linked_face_mana_value = None;
            chars.colors = left.colors.union(right.colors);
            chars.compiled_card_text = [
                left.compiled_card_text.as_str(),
                right.compiled_card_text.as_str(),
            ]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
            .into();
            let mut labels = left.ability_labels.clone();
            labels.extend(right.ability_labels.iter().cloned());
            chars.ability_labels = labels.into();
            let mut abilities = left.abilities.as_ref().clone();
            abilities.extend(right.abilities.iter().cloned());
            replace_rules_text_abilities(chars, abilities, origin, false);
            chars.static_abilities = extract_static_abilities(&chars.abilities).into();
        }
    }
}

fn clear_locked_room_text(chars: &mut CalculatedCharacteristics) {
    chars.name = "".into();
    chars.set_alternate_name(None);
    chars.mana_cost = None;
    chars.linked_face_mana_value = None;
    // CR 202.2b: with no mana cost (and no color indicator or CDA), the
    // locked Room is colorless.
    chars.colors = ColorSet::COLORLESS;
    chars.abilities.clear();
    chars.static_abilities = SharedVec::default();
    chars.ability_labels = SharedVec::default();
    chars.compiled_card_text = Arc::from("");
}

/// Whether a level symbol's 7b base P/T (timestamp `level_timestamp`) must be
/// applied before `effect` (CR 711.2b, 613.7): effects in later sublayers, and
/// later-timestamped 7b effects, apply on top of it.
fn level_pt_precedes(effect: &ContinuousEffect, level_timestamp: u64) -> bool {
    effect.modification.pt_sublayer().is_some_and(|sublayer| {
        sublayer > PtSublayer::Setting
            || (sublayer == PtSublayer::Setting && effect.timestamp > level_timestamp)
    })
}

pub(crate) fn update_world_supertype_since(
    chars: &mut CalculatedCharacteristics,
    had_world: bool,
    transition_timestamp: u64,
) {
    let has_world = chars.supertypes.contains(&Supertype::World);
    match (had_world, has_world) {
        (false, true) => chars.set_world_supertype_since(Some(transition_timestamp)),
        (true, false) => chars.set_world_supertype_since(None),
        _ => {}
    }
}

/// CR 701.54c: the Ring emblem's "Your Ring-bearer is legendary" is a
/// layer-4 effect that applies while the permanent is its controller's
/// Ring-bearer. Being a Ring-bearer is not a copiable value (CR 701.54b), so
/// the supertype is derived here instead of written into the object.
fn apply_ring_bearer_legendary_rule(
    object: &Object,
    chars: &mut CalculatedCharacteristics,
    game: &crate::game_state::GameState,
) {
    if object.zone != Zone::Battlefield || chars.supertypes.contains(&Supertype::Legendary) {
        return;
    }
    let is_ring_bearer = game
        .players
        .iter()
        .any(|player| player.ring_bearer == Some(object.id) && player.id == chars.controller);
    if is_ring_bearer {
        chars.supertypes.push(Supertype::Legendary);
    }
}

pub(crate) fn intrinsic_basic_land_mana_abilities(
    card_types: &[CardType],
    subtypes: &[Subtype],
) -> Vec<Ability> {
    if !card_types.contains(&CardType::Land) {
        return Vec::new();
    }

    [
        Subtype::Plains,
        Subtype::Island,
        Subtype::Swamp,
        Subtype::Mountain,
        Subtype::Forest,
    ]
    .into_iter()
    .filter(|subtype| subtypes.contains(subtype))
    .filter_map(Ability::basic_land_mana)
    .collect()
}

// Intrinsic mana exists at the ability-layer boundary, so layer-six losses
// and replacements can affect it. Its origin is a rule, not the last effect
// that happened to run while deriving the object's characteristics.
fn add_intrinsic_basic_land_mana_abilities(chars: &mut CalculatedCharacteristics) {
    if !chars.card_types.contains(&CardType::Land) {
        return;
    }
    let mut mask = 0u8;
    for subtype in chars.subtypes.iter() {
        mask |= match subtype {
            Subtype::Plains => 1 << 0,
            Subtype::Island => 1 << 1,
            Subtype::Swamp => 1 << 2,
            Subtype::Mountain => 1 << 3,
            Subtype::Forest => 1 << 4,
            _ => 0,
        };
    }
    if mask != 0 {
        chars.abilities.supply_basic_land_mana_mask(mask);
    }
}

pub(crate) fn intrinsic_starting_counter_abilities(
    card_types: &[CardType],
) -> Vec<(ironsmith_core::IntrinsicStartingCounter, Ability)> {
    [
        ironsmith_core::IntrinsicStartingCounter::Loyalty,
        ironsmith_core::IntrinsicStartingCounter::Defense,
    ]
    .into_iter()
    .filter(|rule| card_types.contains(&rule.card_type()))
    .map(|rule| {
        (
            rule,
            Ability::static_ability(StaticAbility::intrinsic_starting_counters(rule)),
        )
    })
    .collect()
}

fn add_intrinsic_abilities(chars: &mut CalculatedCharacteristics) {
    if chars.abilities.expand_color_variants(chars.colors) {
        chars.static_abilities = extract_static_abilities(&chars.abilities).into();
    }
    if chars.subtypes.contains(&Subtype::Saga) {
        let rule = ironsmith_core::IntrinsicStartingCounter::Lore;
        let ability = StaticAbility::intrinsic_starting_counters(rule);
        chars.static_abilities.push(ability.clone());
        chars.abilities.push_with_origin(Ability::static_ability(ability), AbilityOrigin::IntrinsicStartingCounters(rule));
    }
    add_intrinsic_land_and_card_type_abilities(chars);
}

fn add_intrinsic_land_and_card_type_abilities(chars: &mut CalculatedCharacteristics) {
    add_intrinsic_basic_land_mana_abilities(chars);
    for (rule, ability) in intrinsic_starting_counter_abilities(&chars.card_types) {
        if let AbilityKind::Static(static_ability) = &ability.kind {
            chars.static_abilities.push(static_ability.clone());
        }
        chars
            .abilities
            .push_with_origin(ability, AbilityOrigin::IntrinsicStartingCounters(rule));
    }
}

// Share this operation across all layer routes: the CR 305.7 type-rule
// loss supplies new-type mana before ordinary layer-six grants and losses.
pub(crate) fn remove_land_rules_text_abilities(chars: &mut CalculatedCharacteristics) {
    // Ordinary continuous grants run after this precedence class. Earlier
    // Effect origins include layer1 copy exceptions/text boxes and are removed.
    chars
        .abilities
        .retain_with_origin(|_, origin| origin.is_independent_early_grant());
    chars.static_abilities = extract_static_abilities(&chars.abilities).into();
    add_intrinsic_land_and_card_type_abilities(chars);
}

fn remove_all_abilities_for_effect(
    effect: &ContinuousEffect,
    chars: &mut CalculatedCharacteristics,
) {
    chars.abilities.casting_ability_loss = Some(effect.timestamp);
    if is_land_type_rules_text_ability_loss(effect) {
        remove_land_rules_text_abilities(chars);
    } else {
        chars.abilities.clear();
        chars.static_abilities.clear();
    }
}

/// Context needed for calculating characteristics.
pub struct CalculationContext<'a> {
    pub objects: &'a ObjectMap,
    pub effects: &'a ContinuousEffectManager,
    pub battlefield: &'a [ObjectId],
    pub game: &'a crate::game_state::GameState,
    pub current_object: ObjectId,
}

impl ContinuousEffectManager {
    /// Calculate characteristics for an object, applying all continuous effects.
    pub fn calculate_characteristics(
        &self,
        object_id: ObjectId,
        objects: &ObjectMap,
        battlefield: &[ObjectId],
        game: &crate::game_state::GameState,
    ) -> Option<CalculatedCharacteristics> {
        if let Some(chars) = in_progress_characteristics(game, object_id) {
            return Some(chars);
        }
        let object = objects.get(&object_id)?;

        let ctx = CalculationContext {
            objects,
            effects: self,
            battlefield,
            game,
            current_object: object_id,
        };

        Some(calculate_with_layers(object, &ctx))
    }
}

/// Calculate characteristics for an object using a provided list of effects.
///
/// This function is used when effects need to include dynamically generated
/// effects (e.g., from static abilities) in addition to registered effects.
pub fn calculate_characteristics_with_effects(
    object_id: ObjectId,
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
) -> Option<CalculatedCharacteristics> {
    if let Some(chars) = in_progress_characteristics(game, object_id) {
        return Some(chars);
    }
    if effects.is_empty()
        && let Some(mut calculated) =
            game.effect_free_characteristics_batch(&[object_id], objects, battlefield, commanders)
    {
        return calculated.remove(&object_id);
    }
    let object = objects.get(&object_id)?;

    // A permanent's characteristics come from one pass over the board, the
    // same pass a clean refresh caches. Every permanent in it is an in-progress
    // calculation, so a condition or filter read made mid-pass ("as long as you
    // control another Dwarf") sees that permanent's current layer view. The
    // one-object pass instead answered each such read with a full pass of its
    // own, whose dependency baseline re-ran every permanent and re-read the same
    // condition: a 10-permanent board took thousands of passes per action.
    // A card off the battlefield takes the board pass as well whenever its own
    // one-object pass would have to build those baselines.
    Some(calculate_single_with_board_pass(
        object, objects, effects, battlefield, commanders, game,
    ))
}

/// One object's characteristics when no continuous effect exists. With no
/// effects nothing applies across objects, so the layer batch's result for
/// each object is this direct calculation (the `shadow-continuous` feature
/// asserts batch == direct in general).
pub(crate) fn calculate_effect_free_direct(
    object: &Object,
    objects: &ObjectMap,
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
) -> CalculatedCharacteristics {
    calculate_with_layers_direct_internal(
        object,
        objects,
        &[],
        battlefield,
        commanders,
        game,
        DependencySortMode::Baseline,
        true,
    )
}

/// CR 611.2c. These instructions cannot change another instruction's
/// targets, source, activation or values. Pass the entire list through the
/// ordinary layer sorter, including when two instructions share a recipient.
/// Exclude multi-part effects whose earlier layers can start a group.
pub(crate) fn independent_layers(effects: &[ContinuousEffect]) -> bool {
    !effects.is_empty() && effects.iter().all(|effect| isolated_target(effect).is_some())
}

fn isolated_target(effect: &ContinuousEffect) -> Option<ObjectId> {
    let EffectSourceType::Resolution { locked_targets } = &effect.source_type else {
        return None;
    };
    let [id] = locked_targets.as_slice() else {
        return None;
    };
    if effect.group.is_some()
        || effect.linked_exile_self_grant_owner.is_some()
        || effect.condition.is_some()
        || effect.originating_static_ability.is_some()
        || effect.originating_ability.is_some()
        || effect.live_copy_source.is_some()
        || effect.has_source_controller_context()
        || !matches!(effect.duration, Until::EndOfTurn | Until::Forever)
        || !matches!(effect.applies_to, EffectTarget::Specific(target) if target == *id)
            && !matches!(effect.applies_to, EffectTarget::AllPermanents)
    {
        return None;
    }
    match &effect.modification {
        Modification::AddAbility(ability) if ability.activity_is_constant() => Some(*id),
        Modification::ModifyPowerToughness { .. } => Some(*id),
        _ => None,
    }
}

/// Same layers, counters, timestamps and ability origins as a board
/// calculation, evaluated only for the independent recipient.
pub(crate) fn calculate_isolated_recipient(
    object: &Object,
    effects: &[ContinuousEffect],
    game: &crate::game_state::GameState,
) -> CalculatedCharacteristics {
    debug_assert!(independent_layers(effects));
    debug_assert!(effects.iter().any(|effect| isolated_target(effect) == Some(object.id)));
    crate::perf::work(crate::perf::Work::SingleCharacteristic);
    calculate_with_layers_direct_internal(
        object,
        game.objects_map(),
        effects,
        &game.battlefield,
        game.commander_objects(),
        game,
        DependencySortMode::Baseline,
        true,
    )
}

/// Effect-store timestamps an effect-free calculation of `object` reads:
/// entry, entry-or-attachment, and ability-counter timestamps. They live
/// outside the object, so a reused result must also match these.
pub(crate) fn effect_free_object_timestamps(
    object: &Object,
    game: &crate::game_state::GameState,
) -> (Option<u64>, Option<u64>, Vec<(u64, CounterType)>) {
    let manager = &game.effect_store.continuous_effects;
    (
        manager.get_entry_timestamp(object.id),
        manager.get_object_timestamp(object.id),
        layer_resolution::ability_counter_timestamps(object, manager),
    )
}

pub(crate) fn calculate_characteristics_batch_with_effects(
    ids: &[ObjectId],
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
) -> HashMap<ObjectId, CalculatedCharacteristics> {
    if effects.is_empty()
        && let Some(calculated) =
            game.effect_free_characteristics_batch(ids, objects, battlefield, commanders)
    {
        return calculated;
    }
    crate::perf::work_n(crate::perf::Work::BatchCharacteristicObjects, ids.len() as u64);
    if ids.len() > 1 {
        let mut calculated = HashMap::with_capacity(ids.len());
        let mut pending = Vec::with_capacity(ids.len());
        for &id in ids {
            if let Some(chars) = in_progress_characteristics(game, id) {
                calculated.insert(id, chars);
                continue;
            }
            if !objects.contains_key(&id) {
                continue;
            }
            pending.push(id);
        }

        if pending.len() > 1 {
            let batch = calculate_characteristics_layer_batch_with_effects(
                &pending,
                objects,
                effects,
                battlefield,
                commanders,
                game,
            );
            #[cfg(feature = "shadow-continuous")]
            game.with_shadow_characteristic_evaluation(|| {
                for (&id, chars) in &batch {
                    let object = objects
                        .get(&id)
                        .expect("batch returned characteristics for an unknown object");
                    let expected = calculate_with_layers_direct_internal(
                        object,
                        objects,
                        effects,
                        battlefield,
                        commanders,
                        game,
                        DependencySortMode::Baseline,
                        true,
                    );
                    assert_eq!(
                        format!("{chars:?}"),
                        format!("{expected:?}"),
                        "layer batch characteristic path diverged for object #{}",
                        id.0
                    );
                }
            });
            calculated.extend(batch);
        } else {
            for id in pending {
                let object = objects
                    .get(&id)
                    .expect("pending batch id should have an object");
                let chars = calculate_single_with_board_pass(
                    object, objects, effects, battlefield, commanders, game,
                );
                calculated.insert(id, chars);
            }
        }
        return calculated;
    }

    let mut calculated = HashMap::with_capacity(ids.len());

    for &id in ids {
        if let Some(chars) = in_progress_characteristics(game, id) {
            calculated.insert(id, chars);
            continue;
        }
        let Some(object) = objects.get(&id) else {
            continue;
        };
        calculated.insert(
            id,
            calculate_single_with_board_pass(
                object, objects, effects, battlefield, commanders, game,
            ),
        );
    }

    calculated
}

/// One requested object of a batch. A permanent takes the same board pass as
/// `calculate_characteristics_with_effects`: every permanent is then an
/// in-progress calculation, so a value that counts over the battlefield
/// (domain, "for each creature you control") reads each permanent's current
/// layer view. The one-object pass answered each such read with a full pass
/// of its own, and two such permanents nested those passes inside each other.
/// The cards outside the battlefield whose single read takes a whole-board
/// pass (see `calculate_single_with_board_pass`). Reading several of them one
/// at a time repeats that pass for each.
pub(crate) fn off_battlefield_objects_needing_board_pass(
    ids: &[ObjectId],
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    game: &crate::game_state::GameState,
) -> Vec<ObjectId> {
    if battlefield.is_empty() {
        return Vec::new();
    }
    let mut by_layer: HashMap<Layer, Vec<&ContinuousEffect>> = HashMap::with_capacity(7);
    for effect in effects {
        by_layer.entry(effect.modification.layer()).or_default().push(effect);
    }
    let baseline_layers: Vec<&Vec<&ContinuousEffect>> = by_layer
        .values()
        .filter(|layer_effects| crate::dependency::needs_baseline_dependency_sort(layer_effects, game))
        .collect();
    if baseline_layers.is_empty() {
        return Vec::new();
    }
    let started = rustc_hash::FxHashSet::default();
    ids.iter()
        .copied()
        .filter(|id| {
            objects.get(id).is_some_and(|object| {
                object.zone != Zone::Battlefield
                    && baseline_layers.iter().any(|layer_effects| {
                        layer_effects_may_reach_object(layer_effects, &started, object, objects)
                    })
            })
        })
        .collect()
}

fn calculate_single_with_board_pass(
    object: &Object,
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
) -> CalculatedCharacteristics {
    crate::perf::work(crate::perf::Work::SingleCharacteristic);
    if let Some(chars) = game.characteristicless_face_down_characteristics(object.id) {
        return chars;
    }
    let board_pass = if object.zone == Zone::Battlefield {
        battlefield.len() > 1
    } else {
        // Off the battlefield the one-object pass is the cheap one, unless a
        // layer that may reach this card needs a dependency baseline. That
        // baseline derives every covered object, each with baselines of its
        // own for the earlier layers; the board pass builds one per layer.
        !battlefield.is_empty() && {
            let mut by_layer: HashMap<Layer, Vec<&ContinuousEffect>> = HashMap::with_capacity(7);
            for effect in effects {
                by_layer.entry(effect.modification.layer()).or_default().push(effect);
            }
            let started = rustc_hash::FxHashSet::default();
            by_layer.values().any(|layer_effects| {
                layer_effects_may_reach_object(layer_effects, &started, object, objects)
                    && crate::dependency::needs_baseline_dependency_sort(layer_effects, game)
            })
        }
    };
    if board_pass
        && let Some(chars) = calculate_characteristics_layer_batch_with_effects(
            &[object.id],
            objects,
            effects,
            battlefield,
            commanders,
            game,
        )
        .remove(&object.id)
    {
        return chars;
    }
    calculate_with_layers_direct_internal(
        object,
        objects,
        effects,
        battlefield,
        commanders,
        game,
        DependencySortMode::Baseline,
        true,
    )
}

fn calculate_characteristics_layer_batch_with_effects(
    ids: &[ObjectId],
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
) -> HashMap<ObjectId, CalculatedCharacteristics> {
    calculate_characteristics_layer_batch_internal(ids, objects, effects, battlefield, commanders, game, false)
}

fn calculate_characteristics_layer_batch_internal(
    ids: &[ObjectId],
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
    copy_only: bool,
) -> HashMap<ObjectId, CalculatedCharacteristics> {
    let _tap_reads = game.derived_tap_read_scope();
    // Only an outermost pass computes final values for everything it covers.
    let capture_extras = !copy_only
        && characteristic_memo_context(game).is_none()
        && BOARD_PASS_EXTRAS.with(|slot| slot.borrow().as_ref().is_some_and(HashMap::is_empty));
    use crate::dependency::needs_baseline_dependency_sort;
    use crate::dependency::sort_layer_effects;
    use crate::dependency::sort_layer_effects_with_baseline_and_started_groups;

    let mut order = Vec::with_capacity(objects.len());
    let mut seen: rustc_hash::FxHashSet<ObjectId> = rustc_hash::FxHashSet::default();
    seen.reserve(objects.len());
    for &id in battlefield {
        if objects.contains_key(&id) && seen.insert(id) {
            order.push(id);
        }
    }

    // Objects no effect can reach keep their printed characteristics in every
    // layer, so only the requested ones among them are worth computing. Most
    // of a real game's objects are library and hand cards.
    let scope = baseline_scope(effects);
    let requested: rustc_hash::FxHashSet<ObjectId> = ids.iter().copied().collect();
    let mut remaining: Vec<_> = objects
        .iter()
        .filter(|(id, object)| {
            (requested.contains(id) || scope.covers(object)) && seen.insert(**id)
        })
        .map(|(id, _)| *id)
        .collect();
    remaining.sort_unstable();
    order.extend(remaining);

    let mut chars_by_id: rustc_hash::FxHashMap<ObjectId, CalculatedCharacteristics> =
        rustc_hash::FxHashMap::with_capacity_and_hasher(order.len(), Default::default());
    for &id in &order {
        let Some(object) = objects.get(&id) else {
            continue;
        };
        let mut chars = if copy_only {
            initial_copiable_layer_frame(object, game)
        } else {
            initial_characteristics(object, game.turn.turn_number, Some(game))
        };
        if chars.world_supertype_since().is_some() {
            let since = game
                .effect_store
                .continuous_effects
                .get_entry_moment(object.id)
                .or(Some(0));
            chars.set_world_supertype_since(since);
        }
        chars_by_id.insert(id, chars);
    }
    let guards = LayerBatchGuard::begin(game, &order, &chars_by_id);

    let mut effects_by_layer: FxMap<Layer, Vec<&ContinuousEffect>> = FxMap::default();
    effects_by_layer.reserve(effects.len().min(7));
    for effect in effects {
        effects_by_layer
            .entry(effect.modification.layer())
            .or_default()
            .push(effect);
    }

    // No instruction can observe the intervening frames when layers 1–6
    // consist solely of intrinsic rules. All objects publish their completed
    // frames below, before layer seven checks sources or sorts dependencies.
    // A copy overlay may itself look up linked faces, so keep those frames.
    let defer_publication = !copy_only
        && effects.iter().all(|effect| effect.modification.layer() == Layer::PowerToughness)
        && chars_by_id.values().all(|chars| !chars.has_copy_overlay);
    let publish_early = |index: usize, chars: &CalculatedCharacteristics| {
        if !defer_publication {
            guards.update(index, chars);
        }
    };
    let mut abilities_removed = rustc_hash::FxHashSet::default();
    let mut started_groups_by_object = rustc_hash::FxHashSet::default();
    let mut started_groups_for_sort = rustc_hash::FxHashSet::default();
    let mut ability_counter_state: rustc_hash::FxHashMap<ObjectId, (Vec<(u64, CounterType)>, usize)> = order
        .iter()
        .filter_map(|id| {
            let object = objects.get(id)?;
            if !object.counters.has_ability_occurrences() {
                return None;
            }
            let counters = ability_counter_timestamps(object, &game.effect_store.continuous_effects);
            (!counters.is_empty()).then_some((*id, (counters, 0)))
        })
        .collect();

    for layer in [
        Layer::Copy,
        Layer::Control,
        Layer::Text,
        Layer::Type,
        Layer::Color,
        Layer::Ability,
    ] {
        if copy_only && layer != Layer::Copy { break; }
        if layer == Layer::Text {
            for (idx,&id) in order.iter().enumerate() {
                if let (Some(object),Some(chars))=(objects.get(&id),chars_by_id.get_mut(&id)) {
                    let had_err = chars.text_change_error().is_some();
                    let prev_len = chars.abilities.len();
                    optional_text_fragments::apply_cast_choice(chars,object);
                    if (!had_err && chars.text_change_error().is_some()) || chars.abilities.len() != prev_len || !chars.text_changes().is_empty() {
                        publish_early(idx, chars);
                    }
                }
            }
        }
        if layer == Layer::Ability {
            let mut dirty = Vec::new();
            for (idx, &id) in order.iter().enumerate() {
                let (Some(object), Some(chars)) = (objects.get(&id), chars_by_id.get_mut(&id))
                else {
                    continue;
                };
                let prev_len = chars.abilities.len();
                let prev_static_len = chars.static_abilities.len();
                add_intrinsic_abilities(chars);
                game.apply_deploy_creatures_ability_layer(object, chars);
                if !defer_publication
                    && (chars.abilities.len() != prev_len
                        || chars.static_abilities.len() != prev_static_len)
                {
                    dirty.push(idx);
                }
            }
            guards.update_batch(&dirty, &order, &chars_by_id);
        }
        let Some(layer_effects) = effects_by_layer.get(&layer) else {
            if layer == Layer::Copy {
                for (idx, &id) in order.iter().enumerate() {
                    let Some(object) = objects.get(&id) else {
                        continue;
                    };
                    let Some(chars) = chars_by_id.get_mut(&id) else {
                        continue;
                    };
                    let had_world = chars.supertypes.contains(&Supertype::World);
                    let world_before = chars.world_supertype_since();
                    let may_touch_copy = object.face_down_cast_state.is_some()
                        || (!copy_only
                            && object.zone == Zone::Battlefield
                            && ((chars.has_copy_overlay
                                && chars
                                    .copy_values
                                    .as_deref()
                                    .is_some_and(copied_values_are_room))
                                || game.room_has_no_unlocked_door(object.id)));
                    if may_touch_copy {
                        apply_face_down_layer(object, chars);
                        if !copy_only {
                            apply_room_no_unlocked_door_layer(object, chars, game);
                        }
                    }
                    if may_touch_copy || had_world {
                        update_world_supertype_since(
                            chars,
                            had_world,
                            game.effect_store
                                .continuous_effects
                                .get_entry_timestamp(object.id)
                                .unwrap_or(0),
                        );
                    }
                    if may_touch_copy || chars.world_supertype_since() != world_before {
                        publish_early(idx, chars);
                    }
                }
            }
            if layer == Layer::Type {
                for (idx, &id) in order.iter().enumerate() {
                    let Some(object) = objects.get(&id) else {
                        continue;
                    };
                    let Some(chars) = chars_by_id.get_mut(&id) else {
                        continue;
                    };
                    let prev_types = chars.card_types.len();
                    let prev_supers = chars.supertypes.len();
                    apply_ring_bearer_legendary_rule(object, chars, game);
                    if chars.card_types.len() != prev_types
                        || chars.supertypes.len() != prev_supers
                    {
                        publish_early(idx, chars);
                    }
                }
            }
            if layer == Layer::Ability {
                for (idx, &id) in order.iter().enumerate() {
                    let (Some(object), Some(chars), Some((counters, next_counter))) = (
                        objects.get(&id),
                        chars_by_id.get_mut(&id),
                        ability_counter_state.get_mut(&id),
                    ) else {
                        continue;
                    };
                    let before = *next_counter;
                    let prev_abilities = chars.abilities.len();
                    let prev_statics = chars.static_abilities.len();
                    apply_ability_counters_through(object, chars, counters, next_counter, None);
                    prune_ability_gain_prohibitions(chars);
                    if *next_counter != before
                        || chars.abilities.len() != prev_abilities
                        || chars.static_abilities.len() != prev_statics
                    {
                        publish_early(idx, chars);
                    }
                }
            }
            continue;
        };
        let needs_source_tracking =
            layer_needs_source_activity_tracking(layer_effects, effects.iter(), layer);
        if !needs_source_tracking
            && (layer != Layer::Ability || ability_counter_state.is_empty())
            && order.iter().all(|id| {
                objects.get(id).is_none_or(|obj| {
                    !layer_effects_may_reach_object(
                        layer_effects,
                        &started_groups_for_sort,
                        obj,
                        objects,
                    )
                })
            })
        {
            continue;
        }
        let mut source_state = if needs_source_tracking {
            tracked_source_ids_for_layer(layer_effects)
                .into_iter()
                .filter_map(|id| chars_by_id.get(&id).cloned().map(|chars| (id, chars)))
                .collect()
        } else {
            rustc_hash::FxHashMap::default()
        };

        let sorted_effects = if needs_baseline_dependency_sort(layer_effects, game) {
            let baseline = chars_by_id.clone();
            sort_layer_effects_with_baseline_and_started_groups(
                layer_effects,
                &baseline,
                objects,
                game,
                &started_groups_for_sort,
            )
        } else {
            sort_layer_effects(layer_effects)
        };

        let mut applicability_cache = Vec::new();
        for effect in sorted_effects {
            if effect.has_source_controller_context()
                && !chars_by_id.contains_key(&effect.source_controller_context_host())
            {
                // A missing static host cannot supply an active static effect.
                continue;
            }
            let bound_effect = bind_effect_controller_to_layer_frame(effect, &chars_by_id);
            let effect = bound_effect.as_ref();
            if layer == Layer::Ability && !ability_counter_state.is_empty() {
                for (idx, &id) in order.iter().enumerate() {
                    let (Some(object), Some(chars), Some((counters, next_counter))) = (
                        objects.get(&id),
                        chars_by_id.get_mut(&id),
                        ability_counter_state.get_mut(&id),
                    ) else {
                        continue;
                    };
                    let before = *next_counter;
                    if !is_land_type_rules_text_ability_loss(effect) {
                        apply_ability_counters_through(
                            object,
                            chars,
                            counters,
                            next_counter,
                            Some(effect.timestamp),
                        );
                    }
                    if *next_counter != before {
                        prune_ability_gain_prohibitions(chars);
                        guards.update(idx, chars);
                    }
                }
            }
            if !continuous_effect_duration_is_active(effect, game) {
                continue;
            }
            let condition_active = continuous_effect_condition_is_active(effect, game);
            let group_started =
                continuous_effect_group_started_for_any_object(effect, &started_groups_by_object);
            if !condition_active && !group_started {
                continue;
            }
            let source_active =
                !needs_source_tracking || effect_source_is_active(effect, &source_state);
            if needs_source_tracking {
                advance_layer_batch_source_state(
                    &mut source_state,
                    effect,
                    objects,
                    battlefield,
                    commanders,
                    game,
                    &started_groups_by_object,
                    source_active,
                );
            }
            let affected = affected_objects_for_effect(
                effect,
                layer,
                &order,
                objects,
                &chars_by_id,
                &started_groups_by_object,
                condition_active,
                needs_source_tracking,
                source_active,
                game,
                &mut applicability_cache,
            );

            for (_, id) in &affected {
                let Some(object) = objects.get(id) else {
                    continue;
                };
                let Some(chars) = chars_by_id.get_mut(id) else {
                    continue;
                };
                let mut removed = abilities_removed.contains(id);
                let had_world = chars.supertypes.contains(&Supertype::World);
                apply_modification_to_chars(
                    effect,
                    chars,
                    objects,
                    &mut removed,
                    effect.controller,
                    effect.source,
                    object,
                    effects,
                    battlefield,
                    commanders,
                    game,
                );
                update_world_supertype_since(
                    chars,
                    had_world,
                    effect.timestamp.max(
                        game.effect_store
                            .continuous_effects
                            .get_entry_timestamp(object.id)
                            .unwrap_or(0),
                    ),
                );
                if removed {
                    abilities_removed.insert(*id);
                }
            }

            for (idx, id) in affected {
                if let Some(group) = effect.group {
                    started_groups_by_object.insert((group, id));
                    started_groups_for_sort.insert(group);
                }
                if let Some(chars) = chars_by_id.get(&id) {
                    guards.update(idx, chars);
                }
            }
        }

        if layer == Layer::Copy {
            for (idx, &id) in order.iter().enumerate() {
                let Some(object) = objects.get(&id) else {
                    continue;
                };
                let Some(chars) = chars_by_id.get_mut(&id) else {
                    continue;
                };
                let had_world = chars.supertypes.contains(&Supertype::World);
                let world_before = chars.world_supertype_since();
                let may_touch_copy = object.face_down_cast_state.is_some()
                    || (!copy_only
                        && object.zone == Zone::Battlefield
                        && ((chars.has_copy_overlay
                            && chars
                                .copy_values
                                .as_deref()
                                .is_some_and(copied_values_are_room))
                            || game.room_has_no_unlocked_door(object.id)));
                if may_touch_copy {
                    apply_face_down_layer(object, chars);
                    if !copy_only {
                        apply_room_no_unlocked_door_layer(object, chars, game);
                    }
                }
                if may_touch_copy || had_world {
                    update_world_supertype_since(
                        chars,
                        had_world,
                        game.effect_store
                            .continuous_effects
                            .get_entry_timestamp(object.id)
                            .unwrap_or(0),
                    );
                }
                if may_touch_copy || chars.world_supertype_since() != world_before {
                    guards.update(idx, chars);
                }
            }
        } else if layer == Layer::Type {
            for (idx, &id) in order.iter().enumerate() {
                let Some(object) = objects.get(&id) else {
                    continue;
                };
                let Some(chars) = chars_by_id.get_mut(&id) else {
                    continue;
                };
                let prev_types = chars.card_types.len();
                let prev_supers = chars.supertypes.len();
                apply_ring_bearer_legendary_rule(object, chars, game);
                if chars.card_types.len() != prev_types
                    || chars.supertypes.len() != prev_supers
                {
                    guards.update(idx, chars);
                }
            }
        } else if layer == Layer::Ability {
            for (idx, &id) in order.iter().enumerate() {
                let (Some(object), Some(chars), Some((counters, next_counter))) = (
                    objects.get(&id),
                    chars_by_id.get_mut(&id),
                    ability_counter_state.get_mut(&id),
                ) else {
                    continue;
                };
                let before = *next_counter;
                let prev_abilities = chars.abilities.len();
                let prev_statics = chars.static_abilities.len();
                apply_ability_counters_through(object, chars, counters, next_counter, None);
                prune_ability_gain_prohibitions(chars);
                if *next_counter != before
                    || chars.abilities.len() != prev_abilities
                    || chars.static_abilities.len() != prev_statics
                {
                    guards.update(idx, chars);
                }
            }
        }
    }

    if copy_only { return chars_by_id.into_iter().collect(); }

    let mut pending_level_pt: rustc_hash::FxHashMap<ObjectId, (i32, i32, u64)> =
        rustc_hash::FxHashMap::default();
    let mut counters_applied_before_switch: rustc_hash::FxHashSet<ObjectId> =
        rustc_hash::FxHashSet::default();
    for (idx, &id) in order.iter().enumerate() {
        let Some(object) = objects.get(&id) else {
            continue;
        };
        let Some(chars) = chars_by_id.get_mut(&id) else {
            continue;
        };
        let prev_pt = (chars.power, chars.toughness);
        let prev_abilities_len = chars.abilities.len();
        fill_missing_creature_pt(chars);
        chars.record_base_pt();
        // CR 711.2b: level P/T is a 7b effect with the leveler's timestamp;
        // it's applied in timestamp order with the other P/T effects below.
        let mut has_level_pt = false;
        if let Some((lp, lt, grant)) = get_level_ability_pt_with_grant(object, &chars.abilities) {
            let timestamp = game
                .effect_store
                .continuous_effects
                .get_object_timestamp(id)
                .unwrap_or(0)
                .max(grant.unwrap_or(0));
            pending_level_pt.insert(id, (lp, lt, timestamp));
            has_level_pt = true;
        }
        apply_level_granted_abilities(object, chars);
        prune_ability_gain_prohibitions(chars);
        if has_level_pt
            || (chars.power, chars.toughness) != prev_pt
            || chars.abilities.len() != prev_abilities_len
        {
            guards.update(idx, chars);
        }
    }

    if let Some(pt_effects) = effects_by_layer.get(&Layer::PowerToughness) {
        let needs_source_tracking =
            layer_needs_source_activity_tracking(pt_effects, effects.iter(), Layer::PowerToughness);
        let any_reaches = needs_source_tracking
            || !pending_level_pt.is_empty()
            || order.iter().any(|id| {
                objects.get(id).is_some_and(|obj| {
                    layer_effects_may_reach_object(
                        pt_effects,
                        &started_groups_for_sort,
                        obj,
                        objects,
                    )
                })
            });
        if any_reaches {
        let mut source_state = if needs_source_tracking {
            tracked_source_ids_for_layer(pt_effects)
                .into_iter()
                .filter_map(|id| chars_by_id.get(&id).cloned().map(|chars| (id, chars)))
                .collect()
        } else {
            rustc_hash::FxHashMap::default()
        };
        let sorted_pt = if needs_baseline_dependency_sort(pt_effects, game) {
            let baseline = chars_by_id.clone();
            sort_layer_effects_with_baseline_and_started_groups(
                pt_effects,
                &baseline,
                objects,
                game,
                &started_groups_for_sort,
            )
        } else {
            sort_layer_effects(pt_effects)
        };

        let mut applicability_cache = Vec::new();
        for effect in sorted_pt {
            if effect.has_source_controller_context()
                && !chars_by_id.contains_key(&effect.source_controller_context_host())
            {
                // A missing static host cannot supply an active static effect.
                continue;
            }
            let bound_effect = bind_effect_controller_to_layer_frame(effect, &chars_by_id);
            let effect = bound_effect.as_ref();
            if !continuous_effect_duration_is_active(effect, game) {
                continue;
            }
            let condition_active = continuous_effect_condition_is_active(effect, game);
            let group_started =
                continuous_effect_group_started_for_any_object(effect, &started_groups_by_object);
            if !condition_active && !group_started {
                continue;
            }
            let source_active =
                !needs_source_tracking || effect_source_is_active(effect, &source_state);
            if needs_source_tracking {
                advance_layer_batch_source_state(
                    &mut source_state,
                    effect,
                    objects,
                    battlefield,
                    commanders,
                    game,
                    &started_groups_by_object,
                    source_active,
                );
            }
            let affected = affected_objects_for_effect(
                effect,
                Layer::PowerToughness,
                &order,
                objects,
                &chars_by_id,
                &started_groups_by_object,
                condition_active,
                needs_source_tracking,
                source_active,
                game,
                &mut applicability_cache,
            );

            for (_, id) in &affected {
                let Some(object) = objects.get(id) else {
                    continue;
                };
                let Some(chars) = chars_by_id.get_mut(id) else {
                    continue;
                };
                if let Some(&(lp, lt, timestamp)) = pending_level_pt.get(id)
                    && level_pt_precedes(effect, timestamp)
                {
                    chars.power = Some(lp);
                    chars.toughness = Some(lt);
                    chars.record_base_pt();
                    pending_level_pt.remove(id);
                }
                // CR 613.4c/613.4d: counters are part of 7c, so they apply
                // before the first 7d switch effect.
                if effect.modification.pt_sublayer() == Some(PtSublayer::Switching)
                    && counters_applied_before_switch.insert(*id)
                {
                    let mut numeric_range_error = chars.numeric_range_error();
                    apply_counter_modifications(
                        object,
                        game,
                        &mut chars.power,
                        &mut chars.toughness,
                        &mut numeric_range_error,
                    );
                    if numeric_range_error.is_some() {
                        chars.set_numeric_range_error(numeric_range_error);
                    }
                }
                let mut removed = abilities_removed.contains(id);
                apply_modification_to_chars(
                    effect,
                    chars,
                    objects,
                    &mut removed,
                    effect.controller,
                    effect.source,
                    object,
                    effects,
                    battlefield,
                    commanders,
                    game,
                );
                if removed {
                    abilities_removed.insert(*id);
                }
            }

            for (idx, id) in affected {
                if let Some(group) = effect.group {
                    started_groups_by_object.insert((group, id));
                    started_groups_for_sort.insert(group);
                }
                if let Some(chars) = chars_by_id.get(&id) {
                    guards.update(idx, chars);
                }
            }
        }
        }
    }

    // Once all ordered effects have run, the only remaining operations
    // that can consult another frame are attachment counters and static
    // activity checks. The other rules only edit this object's fields.
    let final_frames_observable = chars_by_id.values().any(|chars| {
        chars.abilities.iter().any(|ability| matches!(ability.kind, AbilityKind::Static(_)))
    }) || order.iter().any(|id| objects.get(id).is_some_and(|object| !object.attachments.is_empty()));
    for (idx, &id) in order.iter().enumerate() {
        let Some(object) = objects.get(&id) else {
            continue;
        };
        let Some(chars) = chars_by_id.get_mut(&id) else {
            continue;
        };
        let mut final_changed = false;
        let prev_pt = (chars.power, chars.toughness);
        let prev_abilities = chars.abilities.len();
        let prev_statics = chars.static_abilities.len();

        if let Some((lp, lt, _)) = pending_level_pt.remove(&id) {
            chars.power = Some(lp);
            chars.toughness = Some(lt);
            chars.record_base_pt();
            final_changed = true;
        }
        if !counters_applied_before_switch.contains(&id) {
            // Only an attachment (hone) can query another frame here.
            if !object.attachments.is_empty() {
                guards.update(idx, chars);
            }
            let mut numeric_range_error = chars.numeric_range_error();
            apply_counter_modifications(
                object,
                game,
                &mut chars.power,
                &mut chars.toughness,
                &mut numeric_range_error,
            );
            if numeric_range_error.is_some() {
                chars.set_numeric_range_error(numeric_range_error);
                final_changed = true;
            }
            if (chars.power, chars.toughness) != prev_pt {
                final_changed = true;
            }
        }
        prune_ability_gain_prohibitions(chars);
        // A static condition on an earlier permanent may read this
        // object's counter-adjusted power. Publish the entire board before
        // testing activity so battlefield order cannot change the result.
        if final_frames_observable
            && (final_changed
                || (chars.power, chars.toughness) != prev_pt
                || chars.abilities.len() != prev_abilities
                || chars.static_abilities.len() != prev_statics)
        {
            guards.update(idx, chars);
        }
    }
    for (idx, &id) in order.iter().enumerate() {
        let Some(object) = objects.get(&id) else { continue };
        let Some(chars) = chars_by_id.get_mut(&id) else { continue };
        let prev_pt = (chars.power, chars.toughness);
        let prev_statics = chars.static_abilities.len();
        let has_static = chars
            .abilities
            .iter()
            .any(|ability| matches!(ability.kind, AbilityKind::Static(_)));
        refresh_active_static_abilities(chars, game, id);
        clear_type_dependent_numbers(object, chars);
        if final_frames_observable
            && idx + 1 < order.len()
            && (has_static
                || (chars.power, chars.toughness) != prev_pt
                || chars.static_abilities.len() != prev_statics)
        {
            guards.update(idx, chars);
        }
    }

    // Return the frames themselves. A typical board pass already has
    // exactly the requested keys, so it needs neither copies nor a new map.
    if chars_by_id.keys().all(|id| requested.contains(id)) {
        return chars_by_id.into_iter().collect();
    }
    let mut calculated = HashMap::with_capacity(requested.len());
    for &id in &requested {
        if let Some(chars) = chars_by_id.remove(&id) {
            calculated.insert(id, chars);
        }
    }
    if capture_extras {
        BOARD_PASS_EXTRAS.with(|slot| {
            if let Some(extras) = slot.borrow_mut().as_mut() {
                extras.extend(chars_by_id);
            }
        });
    }

    calculated
}

thread_local! {
    /// Filled by one outermost board pass with the objects it computed but
    /// was not asked for. See `capture_board_pass_extras`.
    static BOARD_PASS_EXTRAS: RefCell<Option<HashMap<ObjectId, CalculatedCharacteristics>>> =
        const { RefCell::new(None) };
}

/// Run `calculate` and also return what its first outermost board pass
/// derived beyond the requested objects. A board pass runs every object an
/// effect can reach through the layers (cards in graveyards and libraries
/// under a zoneless filter) and then returned only the permanents asked for;
/// a later read of one of those cards repeated the whole pass for it.
pub(crate) fn capture_board_pass_extras<T>(
    calculate: impl FnOnce() -> T,
) -> (T, HashMap<ObjectId, CalculatedCharacteristics>) {
    let outer = BOARD_PASS_EXTRAS.with(|slot| slot.borrow_mut().replace(HashMap::new()));
    let result = calculate();
    let extras = BOARD_PASS_EXTRAS.with(|slot| std::mem::replace(&mut *slot.borrow_mut(), outer));
    (result, extras.unwrap_or_default())
}

pub(crate) fn calculate_characteristics_with_effects_simple(
    object_id: ObjectId,
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
) -> Option<CalculatedCharacteristics> {
    calculate_characteristics_with_effects_simple_internal(
        object_id,
        objects,
        effects,
        battlefield,
        commanders,
        game,
        true,
    )
}

pub(super) fn calculate_characteristics_with_effects_simple_internal(
    object_id: ObjectId,
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
    include_ability_counters: bool,
) -> Option<CalculatedCharacteristics> {
    let _tap_reads = game.derived_tap_read_scope();
    if let Some(chars) = in_progress_characteristics(game, object_id) {
        return Some(chars);
    }
    let object = objects.get(&object_id)?;

    Some(calculate_with_layers_direct_internal(
        object,
        objects,
        effects,
        battlefield,
        commanders,
        game,
        // A prefix is still a real layer calculation. Earlier layers must
        // honor dependencies before later-layer values or source contexts read
        // them. Baseline construction removes the current and later layers,
        // so this preserves the strictly descending layer recursion boundary.
        DependencySortMode::Baseline,
        include_ability_counters,
    ))
}

thread_local! {
    static LIVE_COPY_FRAMES: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}
struct LiveCopyFrameGuard(usize);
impl Drop for LiveCopyFrameGuard {
    fn drop(&mut self) {
        LIVE_COPY_FRAMES.with(|frames| {
            let removed = frames.borrow_mut().pop();
            debug_assert_eq!(removed, Some(self.0));
        });
    }
}

fn live_copy_frame_active(game: &crate::game_state::GameState) -> bool {
    let key = std::ptr::from_ref(game) as usize;
    LIVE_COPY_FRAMES.with(|frames| frames.borrow().contains(&key))
}

/// Copiable envelopes ignore flip status and retain both printed Room halves.
/// Keep this initialization aligned with copiable_values_with_effects below.
fn initial_copiable_layer_frame(object: &Object, game: &crate::game_state::GameState) -> CalculatedCharacteristics {
    let unflipped = (game.is_flipped(object.id)
        && object.copied_face_values.is_none()
        && object.linked_face_layout == crate::card::LinkedFaceLayout::Flip)
        .then(|| game.linked_face_definition_by_name_or_id(
            object.other_face_name.as_deref(), object.other_face))
        .flatten().map(|definition| {
            let mut normal = object.clone();
            normal.apply_flipped_face(&definition);
            normal
        });
    let mut chars = initial_text_box_characteristics(unflipped.as_ref().unwrap_or(object), Some(game));
    if game.is_room_fully_unlocked(object.id)
        && object.split_combined.as_ref().is_some_and(|combined| combined.unfused_half.is_some())
    {
        let values = CopiableValues::from_object_with_linked_face(object, game);
        copy_characteristics_from_copiable_values(&values, &mut chars, false, &None, &None, &[], None);
    }
    if game.is_flipped(object.id)
        && let Some(values) = &object.copied_face_values
    {
        copy_characteristics_from_copiable_values(values, &mut chars, false, &None, &None, &[], None);
    }
    chars
}

/// Resolve ongoing donors in one global layer-1 projection. Nested reads use
/// its current frame; they never discover statics or recursively solve donors.
fn copy_values_in_layer_frame<'a>(
    effect: &ContinuousEffect,
    frozen: &'a CopiableValues,
    effects: &[ContinuousEffect],
    game: &crate::game_state::GameState,
) -> Option<std::borrow::Cow<'a, CopiableValues>> {
    let Some(source) = effect.live_copy_source else {
        return Some(std::borrow::Cow::Borrowed(frozen));
    };
    let key = std::ptr::from_ref(game) as usize;
    if LIVE_COPY_FRAMES.with(|frames| frames.borrow().contains(&key)) {
        return in_progress_characteristics(game, source)
            .and_then(|mut chars| {
                // A donor's face-down overlay is already part of its copiable
                // envelope even while the global frame is applying layer 1a.
                let object = game.object(source)?;
                apply_face_down_layer(object, &mut chars);
                Some(std::borrow::Cow::Owned(CopiableValues::from_calculated(&chars)))
            });
    }
    LIVE_COPY_FRAMES.with(|frames| frames.borrow_mut().push(key));
    let _frame = LiveCopyFrameGuard(key);
    let copy_effects = effects.iter().filter(|effect| effect.modification.layer() == Layer::Copy)
        // CR 612.6/707.2: full-text substitution is not a copiable effect.
        .filter(|effect| !effect.originating_static_ability.as_ref().is_some_and(|ability|
            ability.id() == StaticAbilityId::SourceHasFullTextOfTopGraveyardCard))
        .cloned().collect::<Vec<_>>();
    let ids = game.object_ids_in_deterministic_order();
    calculate_characteristics_layer_batch_internal(&ids, game.objects_map(), &copy_effects,
        &game.battlefield, game.commander_objects(), game, true)
        .get(&source).map(|chars| std::borrow::Cow::Owned(CopiableValues::from_calculated(chars)))
}

/// Calculate only the values established in layers 1a and 1b.
///
/// Copy effects freeze this result when they begin. In particular, this keeps
/// later type, color, ability, and power/toughness effects out of the copied
/// values while still preserving an earlier copy effect on the source.
pub(crate) fn copiable_values_with_effects(
    object_id: ObjectId,
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
) -> Option<CopiableValues> {
    let object = objects.get(&object_id)?;
    // Flip status isn't copied (CR 707.2, 710.2). Start from the normal
    // half, then apply the donor's copy exceptions and face-down overlay.
    let unflipped = (game.is_flipped(object_id)
        && object.copied_face_values.is_none()
        && object.linked_face_layout == crate::card::LinkedFaceLayout::Flip)
        .then(|| game.linked_face_definition_by_name_or_id(
            object.other_face_name.as_deref(), object.other_face))
        .flatten()
        .map(|definition| {
            let mut normal = object.as_ref().clone();
            normal.apply_flipped_face(&definition);
            normal
        });
    let mut chars = initial_text_box_characteristics(unflipped.as_ref().unwrap_or(object), Some(game));
    // CR 702.103b, 707.2: a bestowed Aura permanent's Aura form comes from its
    // bestow overlay, not a copy effect, so a copy of the permanent is the
    // creature card (Mythos of Illuna copying a bestowed Hopeful Eidolon).
    // A bestowed spell's copy stays bestowed instead (CR 702.103c).
    if object.zone != Zone::Stack
        && let Some(restore) = object.bestow_cast_state.as_deref()
    {
        if let Some(overlay_enchant) = object
            .aura_attach_filter
            .as_ref()
            .map(|metadata| metadata.enchant_ability().instance_id())
        {
            chars.abilities.retain(|ability| {
                !matches!(&ability.kind,
                    AbilityKind::Static(ability) if ability.instance_id() == overlay_enchant)
            });
        }
        chars.card_types = restore.card_types.clone();
        chars.subtypes = restore.subtypes.clone();
        chars.aura_attach_filter = restore
            .aura_attach_filter
            .as_ref()
            .map(|filter| filter.to_owned_value());
        chars.spell_effect = Arc::new(crate::snapshot::SpellProgramState::from_option(
            restore.spell_effect.clone().map(|program| program.to_owned_value()),
        ));
    }
    if game.is_room_fully_unlocked(object_id)
        && object.split_combined.as_ref().is_some_and(|combined| combined.unfused_half.is_some())
    {
        // CR 709.5b/d: both printed halves are copied, but a fully unlocked
        // donor's combined live half must not become the copy's first half.
        let values = CopiableValues::from_object_with_linked_face(object, game);
        copy_characteristics_from_copiable_values(&values, &mut chars, false, &None, &None, &[], None);
    }
    if game.is_flipped(object_id) {
        if let Some(values) = &object.copied_face_values {
            copy_characteristics_from_copiable_values(values, &mut chars, false, &None, &None, &[], None);
        }
    }
    // CR 612.6/707.2: "has the full text of that card" (Volrath's
    // Shapeshifter) is a text-changing effect, not a copy effect, so it
    // contributes nothing to the object's copiable values.
    let layer_effects: Vec<_> = effects
        .iter()
        .filter(|effect| effect.modification.layer() == Layer::Copy)
        .filter(|effect| {
            !effect.originating_static_ability.as_ref().is_some_and(|ability| {
                ability.id()
                    == crate::static_abilities::StaticAbilityId::SourceHasFullTextOfTopGraveyardCard
            })
        })
        .collect();
    // Without a copy instruction there is no nested layer read. The
    // face-down overlay reads only the object and the local frame.
    if layer_effects.is_empty() {
        apply_face_down_layer(object, &mut chars);
        return Some(CopiableValues::from_calculated(&chars));
    }
    let calc_guard = CharacteristicCalculationGuard::begin(game, object.id, &chars);
    let mut started_groups = rustc_hash::FxHashSet::default();

    {
        let needs_source_tracking =
            layer_needs_source_activity_tracking(&layer_effects, effects.iter(), Layer::Copy);
        let baseline = crate::dependency::needs_baseline_dependency_sort(&layer_effects, game)
            .then(|| {
                build_layer_baseline(
                    objects,
                    effects,
                    battlefield,
                    commanders,
                    game,
                    Layer::Copy,
                    None,
                )
            });
        let tracked_source_ids =
            needs_source_tracking.then(|| tracked_source_ids_for_layer(&layer_effects));
        let mut source_state = if needs_source_tracking {
            build_object_baseline_for_ids(
                objects,
                effects,
                battlefield,
                commanders,
                game,
                Layer::Copy,
                None,
                tracked_source_ids
                    .as_ref()
                    .expect("tracked sources should exist when source tracking is enabled"),
            )
        } else {
            rustc_hash::FxHashMap::default()
        };
        let sorted_effects = if let Some(baseline) = baseline.as_ref() {
            crate::dependency::sort_layer_effects_with_baseline_and_started_groups(
                &layer_effects,
                baseline,
                objects,
                game,
                &started_groups,
            )
        } else {
            crate::dependency::sort_layer_effects(&layer_effects)
        };

        for effect in sorted_effects {
            let effect_active = if needs_source_tracking {
                continuous_effect_group_started(effect, &started_groups)
                    || effect_source_is_active(effect, &source_state)
            } else {
                true
            };
            if effect.has_source_controller_context()
                && !objects.contains_key(&effect.source_controller_context_host())
            {
                continue;
            }
            let bound_effect = if needs_source_tracking && effect_active {
                bind_effect_controller_to_layer_frame(effect, &source_state)
            } else {
                std::borrow::Cow::Borrowed(effect)
            };
            let effect = bound_effect.as_ref();
            if needs_source_tracking && effect_active {
                advance_layer_source_state(
                    &mut source_state,
                    effect,
                    objects,
                    battlefield,
                    commanders,
                    game,
                );
            }
            if !effect_active
                || !effect_applies_to_direct_or_started(
                    effect,
                    &started_groups,
                    object,
                    &chars,
                    objects,
                    battlefield,
                    commanders,
                    game,
                )
            {
                continue;
            }
            mark_continuous_effect_group_started(effect, &mut started_groups);
            apply_text_box_modification_to_chars(effect, &mut chars, unflipped.as_ref().unwrap_or(object), false, effects, game);
            calc_guard.update(&chars);
        }
    }

    apply_face_down_layer(object, &mut chars);
    calc_guard.update(&chars);
    Some(CopiableValues::from_calculated(&chars))
}

/// Information for an already selected copy donor (CR 608.2h). This is not
/// permission to select or act on a departed object. Exact incarnation LKI
/// survives later turns; another incarnation of the same card is irrelevant.
pub(crate) fn referenced_copiable_values(
    source: ObjectId,
    game: &crate::game_state::GameState,
) -> Option<CopiableValues> {
    if let Some(snapshot) = game.source_characteristic_lki_snapshot(source, None) {
        return Some(snapshot.copiable_values.clone());
    }
    let effects = game.all_continuous_effects();
    copiable_values_with_effects(source, game.objects_map(), &effects,
        &game.battlefield, game.commander_objects(), game)
}


/// Calculate an object's effective text box after copy/control/text effects.
///
/// This stops before layers 4-7 so callers can inspect text-derived abilities
/// without later grants/removals or P/T changes folded in.
pub fn text_box_characteristics_with_effects(
    object_id: ObjectId,
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
) -> Option<CalculatedCharacteristics> {
    if let Some(chars) = in_progress_characteristics(game, object_id) {
        return Some(chars);
    }
    let object = objects.get(&object_id)?;

    let mut chars = initial_text_box_characteristics(object, Some(game));
    let calc_guard = CharacteristicCalculationGuard::begin(game, object.id, &chars);

    let mut effects_by_layer: rustc_hash::FxHashMap<Layer, Vec<&ContinuousEffect>> =
        rustc_hash::FxHashMap::with_capacity_and_hasher(3, Default::default());
    for effect in effects {
        let layer = effect.modification.layer();
        if matches!(layer, Layer::Copy | Layer::Control | Layer::Text) {
            effects_by_layer.entry(layer).or_default().push(effect);
        }
    }
    let mut started_groups = rustc_hash::FxHashSet::default();

    for layer in [Layer::Copy, Layer::Control, Layer::Text] {
        if layer == Layer::Text {
            optional_text_fragments::apply_cast_choice(&mut chars,object);
            calc_guard.update(&chars);
        }
        let Some(layer_effects) = effects_by_layer.get(&layer) else {
            if layer == Layer::Copy {
                apply_face_down_layer(object, &mut chars);
                calc_guard.update(&chars);
            }
            continue;
        };
        let needs_source_tracking =
            layer_needs_source_activity_tracking(layer_effects, effects.iter(), layer);
        let baseline =
            crate::dependency::needs_baseline_dependency_sort(layer_effects, game).then(|| {
                build_layer_baseline(objects, effects, battlefield, commanders, game, layer, None)
            });
        let tracked_source_ids =
            needs_source_tracking.then(|| tracked_source_ids_for_layer(layer_effects));
        let mut source_state = if needs_source_tracking {
            build_object_baseline_for_ids(
                objects,
                effects,
                battlefield,
                commanders,
                game,
                layer,
                None,
                tracked_source_ids
                    .as_ref()
                    .expect("tracked sources should exist when source tracking is enabled"),
            )
        } else {
            rustc_hash::FxHashMap::default()
        };

        let sorted_effects = if let Some(baseline) = baseline.as_ref() {
            let started_groups_for_sort = crate::dependency::started_groups_for_sort(
                effects.iter(),
                layer,
                baseline,
                objects,
                game,
            );
            crate::dependency::sort_layer_effects_with_baseline_and_started_groups(
                layer_effects,
                baseline,
                objects,
                game,
                &started_groups_for_sort,
            )
        } else {
            crate::dependency::sort_layer_effects(layer_effects)
        };

        for effect in sorted_effects {
            let effect_active = if needs_source_tracking {
                continuous_effect_group_started(effect, &started_groups)
                    || effect_source_is_active(effect, &source_state)
            } else {
                true
            };

            if effect.has_source_controller_context()
                && !objects.contains_key(&effect.source_controller_context_host())
            {
                continue;
            }
            let bound_effect = if needs_source_tracking && effect_active {
                bind_effect_controller_to_layer_frame(effect, &source_state)
            } else {
                std::borrow::Cow::Borrowed(effect)
            };
            let effect = bound_effect.as_ref();
            if needs_source_tracking && effect_active {
                advance_layer_source_state(
                    &mut source_state,
                    effect,
                    objects,
                    battlefield,
                    commanders,
                    game,
                );
            }

            if !effect_active
                || !effect_applies_to_direct_or_started(
                    effect,
                    &started_groups,
                    object,
                    &chars,
                    objects,
                    battlefield,
                    commanders,
                    game,
                )
            {
                continue;
            }

            mark_continuous_effect_group_started(effect, &mut started_groups);
            apply_text_box_modification_to_chars(effect, &mut chars, object, game.is_flipped(object.id), effects, game);
            calc_guard.update(&chars);
        }

        if layer == Layer::Copy {
            apply_face_down_layer(object, &mut chars);
            calc_guard.update(&chars);
        }
    }

    if chars.text_change_error().is_some() { return None; }
    Some(chars)
}

/// Apply the physical component using the characteristics present at this
/// point in layer 1a. Earlier copy effects remain duration-sensitive.
fn apply_merge_component(
    chars: &mut CalculatedCharacteristics,
    object: &Object,
    component_id: crate::ids::StableId,
    on_top: bool,
    effect: &ContinuousEffect,
    game: &crate::game_state::GameState,
) {
    let Some(component) = game.merged_permanent(object.stable_id)
        .and_then(|state| state.components.iter().find(|component| component.object.stable_id == component_id)) else { return; };
    let mut values = CopiableValues::from_object_with_linked_face(&component.object, game);
    if component.face_down {
        values.abilities = Arc::new(Vec::new());
        // Casting and optional-cost declarations are abilities too, although
        // stored outside AbilityKind. A face-down component contributes none.
        values.has_additional_casting_cost = false;
        values.alternative_casts.clear();
        values.optional_costs.clear();
        values.definition_dependencies=Some(crate::snapshot::CopyDefinitionDependencies{ability_counter_definitions:Default::default(),custom_subtypes:Vec::new()});
    }
    if on_top {
        let previous_casting = chars.copy_values.as_ref().map(|previous|
            (previous.alternative_casts.clone(), previous.optional_costs.clone(), previous.has_additional_casting_cost));
        copy_characteristics_from_copiable_values(&values, chars, true, &None, &None, &[], Some(effect.into()));
        if let (Some((alternative,optional,additional)),Some(retained))=(previous_casting,chars.copy_values.as_mut()) {
            let retained=Arc::make_mut(retained);
            retained.has_additional_casting_cost |= additional;
            retained.alternative_casts.extend(alternative);
            retained.optional_costs.extend(optional);
        }
    } else {
        // Match the acquired component ability packet: equal declarations
        // from distinct physical components remain distinct occurrences.
        if let Some(retained)=chars.copy_values.as_mut() {
            let retained=Arc::make_mut(retained);
            retained.has_additional_casting_cost |= values.has_additional_casting_cost;
            retained.alternative_casts.extend(values.alternative_casts.iter().cloned());
            retained.optional_costs.extend(values.optional_costs.iter().cloned());
        }
        if let Some(dependencies)=&values.definition_dependencies {
            if let Some(retained)=chars.copy_values.as_mut(){
                let retained=Arc::make_mut(retained);
                if let Some(packet)=&mut retained.definition_dependencies{packet.include(dependencies);}else{retained.definition_dependencies=Some(dependencies.clone());}
            }
        }
        replace_rules_text_abilities(chars, values.abilities.as_ref().clone(), Some(effect.into()), true);
        chars.static_abilities = extract_static_abilities(&chars.abilities).into();
    }
}

fn apply_text_box_modification_to_chars(
    effect: &ContinuousEffect,
    chars: &mut CalculatedCharacteristics,
    object: &Object,
    flipped: bool,
    effects: &[ContinuousEffect],
    game: &crate::game_state::GameState,
) {
    canonicalize_subtype_associations(&mut chars.subtypes,game);
    chars.abilities.begin_effect(effect);
    match &effect.modification {
        Modification::MergeComponent { component, on_top } => {
            apply_merge_component(chars, object, *component, *on_top, effect, game);
        }

        Modification::CopyOf {
            copiable_values,
            preserve_source_abilities,
            retain_original_name,
            retain_original_types,
            name_override,
            name_override_surface,
            add_supertypes,
            ..
        } => {
            let Some(copiable_values) = copy_values_in_layer_frame(effect, copiable_values, effects, game) else { return; };
            let retained_types = (*retain_original_types).then(|| (chars.card_types.clone(), chars.supertypes.clone(), chars.subtypes.clone()));
            let retained_name = if *retain_original_name { Some(chars.name.to_string()) } else { name_override.clone() };
            let retained_other_name = chars.copy_values.as_ref().and_then(|values| values.other_copy_face.as_ref()).map(|face| face.name.clone()).unwrap_or_else(|| chars.name.to_string());
            copy_characteristics_from_copiable_values(
                selected_copy_face(copiable_values.as_ref(), flipped),
                chars,
                *preserve_source_abilities,
                &retained_name,
                name_override_surface,
                add_supertypes,
                Some(effect.into()),
            );
            if let Some((card_types, supertypes, subtypes)) = retained_types {
                chars.card_types = card_types; chars.supertypes = supertypes; chars.subtypes = subtypes;
                if let Some(values) = chars.copy_values.as_mut() {
                    let values = Arc::make_mut(values);
                    values.card_types = chars.card_types.to_vec();
                    values.supertypes = chars.supertypes.to_vec();
                    values.subtypes = chars.subtypes.to_vec();
                }
            }
            if *retain_original_name {
                if let Some(other) = chars.copy_values.as_mut().filter(|values| values.other_copy_face.is_some()).and_then(|values| Arc::make_mut(values).other_copy_face.as_mut()) { other.name = retained_other_name; }
            }
        }
        Modification::ChangeController(new_controller) => {
            if game.control_acquisition_allowed(object.id, chars.controller, *new_controller) { chars.controller = *new_controller; }
        }
        Modification::ChangeControllerToEffectController => {
            if game.control_acquisition_allowed(object.id, chars.controller, effect.controller) { chars.controller = effect.controller; }
        }
        Modification::ChangeText { .. } => {}
        Modification::RewriteText(change) => text_changes::apply_text_change(chars, *change, object),
        Modification::RemoveOptionalTextFragments(mask) => optional_text_fragments::apply_removed_mask(chars,*mask,object),
        Modification::SetTextBox(overlay) => {
            chars.compiled_card_text = overlay.compiled_card_text.clone();
            chars.ability_labels = overlay.ability_labels.clone();
            replace_rules_text_abilities(
                chars,
                overlay.abilities.to_vec(),
                Some(effect.into()),
                false,
            );
            chars.static_abilities = extract_static_abilities(&chars.abilities).into();
        }
        Modification::SetName(name) => {
            chars.set_name_set_timestamp(Some(effect.timestamp));
            chars.name = name.clone().into();
            chars.set_alternate_name(None);
        }
        Modification::InsertNameWords {
            words,
            after_word_count,
        } => {
            chars.name = insert_name_sticker_words(&chars.name, words, *after_word_count).into();
        }
        _ => {}
    }
}

/// Apply all layers to calculate final characteristics using provided effects.
fn calculate_with_layers_direct_internal(
    object: &Object,
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
    sort_mode: DependencySortMode,
    include_ability_counters: bool,
) -> CalculatedCharacteristics {
    if let Some(chars) = game.characteristicless_face_down_characteristics(object.id) {
        return chars;
    }
    let _tap_reads = game.derived_tap_read_scope();
    use crate::dependency::needs_baseline_dependency_sort;
    use crate::dependency::sort_layer_effects;
    use crate::dependency::sort_layer_effects_with_baseline_and_started_groups;

    let mut chars = initial_characteristics(object, game.turn.turn_number, Some(game));
    if chars.world_supertype_since().is_some() {
        let since = game
            .effect_store
            .continuous_effects
            .get_entry_moment(object.id)
            .or(Some(0));
        chars.set_world_supertype_since(since);
    }
    // With no instructions in any layer the intrinsic transformations read
    // only this object and raw designations. Attachments are an exception:
    // a hone counter can ask for the Equipment's derived subtypes. Keep a
    // frame for that case, and for any layer that can recursively query us.
    let calc_guard = (!effects.is_empty() || !object.attachments.is_empty()
        || chars.has_copy_overlay || cfg!(feature = "shadow-continuous"))
        .then(|| CharacteristicCalculationGuard::begin(game, object.id, &chars));
    let publish = |chars: &CalculatedCharacteristics| {
        if let Some(guard) = &calc_guard {
            guard.update(chars);
        }
    };
    let mut started_groups = rustc_hash::FxHashSet::default();

    // Group effects by layer for dependency-aware sorting within each layer
    let mut effects_by_layer: FxMap<Layer, Vec<&ContinuousEffect>> = FxMap::default();
    effects_by_layer.reserve(effects.len().min(7));
    for effect in effects {
        effects_by_layer
            .entry(effect.modification.layer())
            .or_default()
            .push(effect);
    }

    // Process layers in order (1-6)
    let layers_1_to_6 = [
        Layer::Copy,
        Layer::Control,
        Layer::Text,
        Layer::Type,
        Layer::Color,
        Layer::Ability,
    ];

    // Track which abilities have been removed (for dependency detection)
    let mut abilities_removed = false;
    let ability_counters = if include_ability_counters {
        ability_counter_timestamps(object, &game.effect_store.continuous_effects)
    } else {
        Vec::new()
    };
    let mut next_ability_counter = 0;

    for layer in layers_1_to_6 {
        if layer == Layer::Text {
            optional_text_fragments::apply_cast_choice(&mut chars,object);
            publish(&chars);
        }
        if layer == Layer::Ability {
            add_intrinsic_abilities(&mut chars);
            game.apply_deploy_creatures_ability_layer(object, &mut chars);
            publish(&chars);
        }
        let layer_effects = match effects_by_layer.get(&layer) {
            Some(effects) => effects,
            None => {
                if layer == Layer::Copy {
                    let had_world = chars.supertypes.contains(&Supertype::World);
                    apply_face_down_layer(object, &mut chars);
                    apply_room_no_unlocked_door_layer(object, &mut chars, game);
                    update_world_supertype_since(
                        &mut chars,
                        had_world,
                        game.effect_store
                            .continuous_effects
                            .get_entry_timestamp(object.id)
                            .unwrap_or(0),
                    );
                    publish(&chars);
                }
                if layer == Layer::Type {
                    apply_ring_bearer_legendary_rule(object, &mut chars, game);
                    publish(&chars);
                }
                if layer == Layer::Ability {
                    apply_ability_counters_through(
                        object,
                        &mut chars,
                        &ability_counters,
                        &mut next_ability_counter,
                        None,
                    );
                    prune_ability_gain_prohibitions(&mut chars);
                    publish(&chars);
                }
                continue;
            }
        };
        let reaches_object =
            layer_effects_may_reach_object(layer_effects, &started_groups, object, objects);
        let needs_source_tracking = reaches_object
            && layer_needs_source_activity_tracking(layer_effects, effects.iter(), layer);
        let needs_sort_baseline = matches!(sort_mode, DependencySortMode::Baseline)
            && reaches_object
            && needs_baseline_dependency_sort(layer_effects, game);
        let baseline = needs_sort_baseline.then(|| {
            build_layer_baseline(objects, effects, battlefield, commanders, game, layer, None)
        });
        let tracked_source_ids =
            needs_source_tracking.then(|| tracked_source_ids_for_layer(layer_effects));
        let mut source_state = if needs_source_tracking {
            build_object_baseline_for_ids(
                objects,
                effects,
                battlefield,
                commanders,
                game,
                layer,
                None,
                tracked_source_ids
                    .as_ref()
                    .expect("tracked sources should exist when source tracking is enabled"),
            )
        } else {
            rustc_hash::FxHashMap::default()
        };

        // Apply dependency-aware sorting within this layer
        let sorted_effects = match sort_mode {
            DependencySortMode::Heuristic => sort_layer_effects(layer_effects),
            DependencySortMode::Baseline => {
                if needs_sort_baseline {
                    let baseline = baseline
                        .as_ref()
                        .expect("baseline should exist when dependency sorting needs it");
                    let started_groups_for_sort = crate::dependency::started_groups_for_sort(
                        effects.iter(),
                        layer,
                        baseline,
                        objects,
                        game,
                    );
                    sort_layer_effects_with_baseline_and_started_groups(
                        layer_effects,
                        baseline,
                        objects,
                        game,
                        &started_groups_for_sort,
                    )
                } else {
                    sort_layer_effects(layer_effects)
                }
            }
        };

        // Apply effects in dependency order
        for effect in sorted_effects {
            if layer == Layer::Ability {
                if !is_land_type_rules_text_ability_loss(effect) {
                    apply_ability_counters_through(
                        object,
                        &mut chars,
                        &ability_counters,
                        &mut next_ability_counter,
                        Some(effect.timestamp),
                    );
                }
                prune_ability_gain_prohibitions(&mut chars);
                publish(&chars);
            }
            let effect_active = if needs_source_tracking {
                continuous_effect_group_started(effect, &started_groups)
                    || effect_source_is_active(effect, &source_state)
            } else {
                true
            };

            if effect.has_source_controller_context()
                && !objects.contains_key(&effect.source_controller_context_host())
            {
                continue;
            }
            let bound_effect = if needs_source_tracking && effect_active {
                bind_effect_controller_to_layer_frame(effect, &source_state)
            } else {
                std::borrow::Cow::Borrowed(effect)
            };
            let effect = bound_effect.as_ref();
            if needs_source_tracking && effect_active {
                advance_layer_source_state(
                    &mut source_state,
                    effect,
                    objects,
                    battlefield,
                    commanders,
                    game,
                );
            }

            if !effect_active {
                continue;
            }

            if !effect_applies_to_direct_or_started(
                effect,
                &started_groups,
                object,
                &chars,
                objects,
                battlefield,
                commanders,
                game,
            ) {
                continue;
            }

            mark_continuous_effect_group_started(effect, &mut started_groups);
            let had_world = chars.supertypes.contains(&Supertype::World);
            apply_modification_to_chars(
                effect,
                &mut chars,
                objects,
                &mut abilities_removed,
                effect.controller,
                effect.source,
                object,
                effects,
                battlefield,
                commanders,
                game,
            );
            update_world_supertype_since(
                &mut chars,
                had_world,
                effect.timestamp.max(
                    game.effect_store
                        .continuous_effects
                        .get_entry_timestamp(object.id)
                        .unwrap_or(0),
                ),
            );
            publish(&chars);
        }

        if layer == Layer::Copy {
            let had_world = chars.supertypes.contains(&Supertype::World);
            apply_face_down_layer(object, &mut chars);
            apply_room_no_unlocked_door_layer(object, &mut chars, game);
            update_world_supertype_since(
                &mut chars,
                had_world,
                game.effect_store
                    .continuous_effects
                    .get_entry_timestamp(object.id)
                    .unwrap_or(0),
            );
            publish(&chars);
        } else if layer == Layer::Type {
            apply_ring_bearer_legendary_rule(object, &mut chars, game);
            publish(&chars);
        } else if layer == Layer::Ability {
            apply_ability_counters_through(
                object,
                &mut chars,
                &ability_counters,
                &mut next_ability_counter,
                None,
            );
            prune_ability_gain_prohibitions(&mut chars);
            publish(&chars);
        }
    }

    // Layer 7: Power/Toughness with proper sublayer handling
    // Process in sublayer order: 7a, 7b, 7c, 7d

    fill_missing_creature_pt(&mut chars);
    chars.record_base_pt();
    // Level abilities apply in 7b with the leveler's timestamp (CR 711.2b);
    // they're interleaved with the other P/T effects by timestamp below.
    let mut pending_level_pt = None;
    let mut counters_applied = false;
    if let Some((lp, lt, grant)) = get_level_ability_pt_with_grant(object, &chars.abilities) {
        let timestamp = game
            .effect_store
            .continuous_effects
            .get_object_timestamp(object.id)
            .unwrap_or(0)
            .max(grant.unwrap_or(0));
        pending_level_pt = Some((lp, lt, timestamp));
    }
    // A new description can survive a prior remove-all instruction.
    apply_level_granted_abilities(object, &mut chars);
    prune_ability_gain_prohibitions(&mut chars);
    publish(&chars);

    // Now process Layer 7 effects from continuous effects
    if let Some(pt_effects) = effects_by_layer.get(&Layer::PowerToughness) {
        let reaches_object =
            layer_effects_may_reach_object(pt_effects, &started_groups, object, objects);
        let needs_source_tracking = reaches_object
            && layer_needs_source_activity_tracking(pt_effects, effects.iter(), Layer::PowerToughness);
        let tracked_source_ids =
            needs_source_tracking.then(|| tracked_source_ids_for_layer(pt_effects));
        let mut source_state = if needs_source_tracking {
            build_object_baseline_for_ids(
                objects,
                effects,
                battlefield,
                commanders,
                game,
                Layer::PowerToughness,
                None,
                tracked_source_ids
                    .as_ref()
                    .expect("tracked sources should exist when source tracking is enabled"),
            )
        } else {
            rustc_hash::FxHashMap::default()
        };

        // Apply dependency-aware sorting within Layer 7 sublayers.
        let sorted_pt = match sort_mode {
            DependencySortMode::Heuristic => sort_layer_effects(pt_effects),
            DependencySortMode::Baseline => {
                if reaches_object && needs_baseline_dependency_sort(pt_effects, game) {
                    let baseline = build_layer_baseline(
                        objects,
                        effects,
                        battlefield,
                        commanders,
                        game,
                        Layer::PowerToughness,
                        None,
                    );
                    let started_groups_for_sort = crate::dependency::started_groups_for_sort(
                        effects.iter(),
                        Layer::PowerToughness,
                        &baseline,
                        objects,
                        game,
                    );
                    sort_layer_effects_with_baseline_and_started_groups(
                        pt_effects,
                        &baseline,
                        objects,
                        game,
                        &started_groups_for_sort,
                    )
                } else {
                    sort_layer_effects(pt_effects)
                }
            }
        };

        for effect in sorted_pt {
            let effect_active = if needs_source_tracking {
                continuous_effect_group_started(effect, &started_groups)
                    || effect_source_is_active(effect, &source_state)
            } else {
                true
            };

            if effect.has_source_controller_context()
                && !objects.contains_key(&effect.source_controller_context_host())
            {
                continue;
            }
            let bound_effect = if needs_source_tracking && effect_active {
                bind_effect_controller_to_layer_frame(effect, &source_state)
            } else {
                std::borrow::Cow::Borrowed(effect)
            };
            let effect = bound_effect.as_ref();
            if needs_source_tracking && effect_active {
                advance_layer_source_state(
                    &mut source_state,
                    effect,
                    objects,
                    battlefield,
                    commanders,
                    game,
                );
            }

            if !effect_active {
                continue;
            }

            if !effect_applies_to_direct_or_started(
                effect,
                &started_groups,
                object,
                &chars,
                objects,
                battlefield,
                commanders,
                game,
            ) {
                continue;
            }

            mark_continuous_effect_group_started(effect, &mut started_groups);
            if let Some((lp, lt, timestamp)) = pending_level_pt
                && level_pt_precedes(effect, timestamp)
            {
                chars.power = Some(lp);
                chars.toughness = Some(lt);
                chars.record_base_pt();
                pending_level_pt = None;
            }
            // CR 613.4c/613.4d: counters are part of 7c, so they apply before
            // the first 7d switch effect.
            if !counters_applied && effect.modification.pt_sublayer() == Some(PtSublayer::Switching)
            {
                let mut numeric_range_error = chars.numeric_range_error();
                apply_counter_modifications(
                    object,
                    game,
                    &mut chars.power,
                    &mut chars.toughness,
                    &mut numeric_range_error,
                );
                if numeric_range_error.is_some() {
                    chars.set_numeric_range_error(numeric_range_error);
                }
                counters_applied = true;
            }
            apply_modification_to_chars(
                effect,
                &mut chars,
                objects,
                &mut abilities_removed,
                effect.controller,
                effect.source,
                object,
                effects,
                battlefield,
                commanders,
                game,
            );
            publish(&chars);
        }
    }

    if let Some((lp, lt, _)) = pending_level_pt {
        chars.power = Some(lp);
        chars.toughness = Some(lt);
        chars.record_base_pt();
    }
    publish(&chars);

    // Apply counter modifications for Layer 7c (after other 7c effects by
    // timestamp) unless a 7d switch already needed them.
    if !counters_applied {
        let mut numeric_range_error = chars.numeric_range_error();
        apply_counter_modifications(
            object,
            game,
            &mut chars.power,
            &mut chars.toughness,
            &mut numeric_range_error,
        );
        if numeric_range_error.is_some() {
            chars.set_numeric_range_error(numeric_range_error);
        }
    }
    publish(&chars);

    prune_ability_gain_prohibitions(&mut chars);
    publish(&chars);

    // A static condition can itself ask for the source's characteristics.
    // Its input is the completed layer-seven frame.
    let _static_guard = (calc_guard.is_none()
        && chars.abilities.iter().any(|ability| matches!(ability.kind, crate::ability::AbilityKind::Static(_))))
        .then(|| CharacteristicCalculationGuard::begin(game, object.id, &chars));
    refresh_active_static_abilities(&mut chars, game, object.id);
    clear_type_dependent_numbers(object, &mut chars);

    chars
}

/// Check if an effect applies to a specific object (direct version without CalculationContext).
fn effect_applies_to_direct(
    effect: &ContinuousEffect,
    object: &Object,
    chars: &CalculatedCharacteristics,
    objects: &ObjectMap,
    _battlefield: &[ObjectId],
    _commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
) -> bool {
    if effect_target_definitely_excludes_object(effect, object, objects) {
        return false;
    }
    if !continuous_effect_duration_and_condition_are_active(effect, game) {
        return false;
    }

    effect_target_applies_to_direct(
        effect,
        object,
        chars,
        objects,
        game,
        &std::cell::OnceCell::new(),
    )
}

fn effect_applies_to_direct_or_started(
    effect: &ContinuousEffect,
    started_groups: &rustc_hash::FxHashSet<ContinuousEffectGroupId>,
    object: &Object,
    chars: &CalculatedCharacteristics,
    objects: &ObjectMap,
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
) -> bool {
    if !continuous_effect_duration_is_active(effect, game) {
        return false;
    }

    if continuous_effect_group_started(effect, started_groups) {
        return true;
    }

    effect_applies_to_direct(
        effect,
        object,
        chars,
        objects,
        battlefield,
        commanders,
        game,
    )
}

fn continuous_effect_group_started(
    effect: &ContinuousEffect,
    started_groups: &rustc_hash::FxHashSet<ContinuousEffectGroupId>,
) -> bool {
    effect
        .group
        .is_some_and(|group| started_groups.contains(&group))
}

fn continuous_effect_group_started_for_object(
    effect: &ContinuousEffect,
    object_id: ObjectId,
    started_groups: &rustc_hash::FxHashSet<(ContinuousEffectGroupId, ObjectId)>,
) -> bool {
    effect
        .group
        .is_some_and(|group| started_groups.contains(&(group, object_id)))
}

fn continuous_effect_group_started_for_any_object(
    effect: &ContinuousEffect,
    started_groups: &rustc_hash::FxHashSet<(ContinuousEffectGroupId, ObjectId)>,
) -> bool {
    effect.group.is_some_and(|group| {
        started_groups
            .iter()
            .any(|(started_group, _)| *started_group == group)
    })
}

fn mark_continuous_effect_group_started(
    effect: &ContinuousEffect,
    started_groups: &mut rustc_hash::FxHashSet<ContinuousEffectGroupId>,
) {
    if let Some(group) = effect.group {
        started_groups.insert(group);
    }
}

pub(crate) fn continuous_effect_duration_and_condition_are_active(
    effect: &ContinuousEffect,
    game: &crate::game_state::GameState,
) -> bool {
    continuous_effect_duration_is_active(effect, game)
        && continuous_effect_condition_is_active(effect, game)
}

pub(crate) fn continuous_effect_condition_is_active(
    effect: &ContinuousEffect,
    game: &crate::game_state::GameState,
) -> bool {
    let _tap_reads = game.derived_tap_read_scope();
    let Some(condition) = &effect.condition else {
        return true;
    };
    let recipient = continuous_effect_fixed_recipient(effect, game);
    if recipient.is_none() && crate::condition_eval::condition_reads_static_recipient(condition) {
        // "Each creature ... as long as it's not attacking": the condition is
        // per recipient, so `effect_target_applies_to_direct` decides it for
        // each object the effect reaches.
        return true;
    }
    continuous_effect_condition_is_active_for(effect, condition, game, recipient)
}

/// Evaluate an effect's condition for one specific recipient object.
pub(crate) fn continuous_effect_condition_is_active_for_object(
    effect: &ContinuousEffect,
    game: &crate::game_state::GameState,
    recipient: ObjectId,
) -> bool {
    let _tap_reads = game.derived_tap_read_scope();
    let Some(condition) = &effect.condition else {
        return true;
    };
    continuous_effect_condition_is_active_for(effect, condition, game, Some(recipient))
}

/// The single object an effect's condition talks about when the effect itself
/// names one ("enchanted creature ... as long as it's blocking", "this
/// creature gets ... as long as it isn't attacking").
fn continuous_effect_fixed_recipient(
    effect: &ContinuousEffect,
    game: &crate::game_state::GameState,
) -> Option<ObjectId> {
    match &effect.applies_to {
        EffectTarget::AttachedTo(source_id) => game
            .object(*source_id)
            .and_then(|source| source.attached_to.and_then(|target| target.object_id())),
        EffectTarget::Source => Some(effect.source),
        EffectTarget::Specific(id) => Some(*id),
        _ => None,
    }
}

fn continuous_effect_condition_is_active_for(
    effect: &ContinuousEffect,
    condition: &crate::ConditionExpr,
    game: &crate::game_state::GameState,
    recipient: Option<ObjectId>,
) -> bool {
    // CR 613.8: an effect's condition may read characteristics that the
    // effect itself changes (Goddric counting nonland entries while it makes
    // itself a Dragon; a Rune asking whether its Equipment is an Equipment
    // while granting that Equipment an ability). Re-entering the same
    // condition evaluates it as though this effect did not apply, which ends
    // the recursion instead of overflowing the stack.
    // Canonicalize the guard key with `static_condition_is_active_with_iterated_player`:
    // conditions that do not read the static recipient must share `(source, None, cond)`
    // so a static check and its generated continuous effect cannot bounce through each other.
    let guard_recipient = recipient
        .filter(|_| crate::condition_eval::condition_reads_static_recipient(condition));
    let Some(_guard) =
        ConditionPredicateEvaluationGuard::enter(effect.source, guard_recipient, condition)
    else {
        return false;
    };
    let iterated_player = match effect.applies_to {
        EffectTarget::AttachedTo(source_id) => game
            .object(source_id)
            .and_then(|source| source.attached_to.and_then(|target| target.object_id()))
            .and_then(|attached_to| game.object(attached_to))
            .map(|attached_object| game.controller_of(attached_object)),
        _ => None,
    };
    let ctx = crate::condition_eval::ExternalEvaluationContext {
        controller: effect.controller,
        source: effect.source,
        defending_player: None,
        attacking_player: None,
        filter_source: Some(effect.source),
        iterated_player,
        triggering_event: None,
        trigger_identity: None,
        ability_index: None,
        options: crate::condition_eval::ExternalEvaluationOptions {
            recipient,
            ..Default::default()
        },
    };
    crate::condition_eval::evaluate_condition_external(game, condition, &ctx)
}

thread_local! {
    /// Conditions currently being evaluated, keyed by effect source and
    /// recipient. The condition pointer is only dereferenced while the frame
    /// that registered it is still on the stack.
    static IN_PROGRESS_CONDITION_PREDICATES: RefCell<Vec<(ObjectId, Option<ObjectId>, *const crate::ConditionExpr)>> =
        const { RefCell::new(Vec::new()) };
}

thread_local! {
    /// Bumped each time a re-entered condition is evaluated as inactive.
    /// Characteristics computed across such a fallback are provisional and
    /// must not be cached.
    static CONDITION_REENTRY_FALLBACKS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A token for a characteristics computation: `None` when no condition
/// evaluation encloses it (its results are final), otherwise the fallback
/// count at its start.
pub(crate) fn provisional_condition_marker() -> Option<u64> {
    let nested =
        IN_PROGRESS_CONDITION_PREDICATES.with(|in_progress| !in_progress.borrow().is_empty());
    nested.then(|| CONDITION_REENTRY_FALLBACKS.with(std::cell::Cell::get))
}

/// Whether a computation that began at `marker` read a condition that an
/// enclosing evaluation had provisionally treated as inactive (CR 613.8
/// self-dependency). Such results are unfit to cache.
pub(crate) fn computed_provisionally(marker: Option<u64>) -> bool {
    marker.is_some_and(|before| CONDITION_REENTRY_FALLBACKS.with(std::cell::Cell::get) != before)
}

pub(crate) struct ConditionPredicateEvaluationGuard;

impl ConditionPredicateEvaluationGuard {
    pub(crate) fn enter(
        source: ObjectId,
        recipient: Option<ObjectId>,
        condition: &crate::ConditionExpr,
    ) -> Option<Self> {
        let reentered = IN_PROGRESS_CONDITION_PREDICATES.with(|in_progress| {
            let mut in_progress = in_progress.borrow_mut();
            let reentered = in_progress
                .iter()
                .any(|(entry_source, entry_recipient, entry)| {
                    *entry_source == source
                        && *entry_recipient == recipient
                        && (std::ptr::eq(*entry, condition)
                        // SAFETY: every entry's pointee is borrowed by a live
                        // outer frame whose guard removes the entry on drop.
                        || unsafe { &**entry } == condition)
                });
            if !reentered {
                in_progress.push((source, recipient, condition as *const _));
                bump_predicate_context_epoch();
            }
            reentered
        });
        if reentered {
            CONDITION_REENTRY_FALLBACKS.with(|count| count.set(count.get().wrapping_add(1)));
        }
        // Lazily: an eager `then_some(Self)` drops a guard on the re-entry
        // path, and that Drop would pop the outer frame's entry.
        (!reentered).then(|| Self)
    }
}

impl Drop for ConditionPredicateEvaluationGuard {
    fn drop(&mut self) {
        IN_PROGRESS_CONDITION_PREDICATES.with(|in_progress| {
            in_progress.borrow_mut().pop();
        });
        bump_predicate_context_epoch();
    }
}

/// Sufficient proof that an effect cannot change the membership test in
/// is_inert_hidden_card. Mirror the exclusions below, including resolution
/// locks and the fallback matcher for unrestricted card filters.
pub(crate) fn excludes_inert_zones(effect: &ContinuousEffect, objects: &ObjectMap) -> bool {
    let hidden = |zone: Zone| matches!(zone, Zone::Hand | Zone::Library | Zone::Graveyard);
    let outside = |id: &ObjectId| objects.get(id).is_none_or(|object| !hidden(object.zone));
    if let EffectSourceType::Resolution { locked_targets } = &effect.source_type {
        return locked_targets.iter().all(outside);
    }
    match &effect.applies_to {
        EffectTarget::Specific(id) => outside(id),
        EffectTarget::Source => outside(&effect.source),
        EffectTarget::AllPermanents | EffectTarget::AllCreatures | EffectTarget::AttachedTo(_) => true,
        EffectTarget::Filter(filter) => {
            filter.specific.as_ref().is_some_and(outside)
                || (filter.source && outside(&effect.source))
                || (filter.zone.is_some_and(|zone| !hidden(zone))
                    && !filter_requires_layered_clone_fallback(filter))
        }
    }
}

// Reject identity/zone mismatches before evaluating conditions, which may
// themselves query characteristics of other objects. Leave dynamic filters
// and characteristics-dependent targeting to the normal layer evaluation.
pub(crate) fn effect_target_definitely_excludes_object(
    effect: &ContinuousEffect,
    object: &Object,
    objects: &ObjectMap,
) -> bool {
    if let EffectSourceType::Resolution { locked_targets } = &effect.source_type {
        return !resolution_effect_zone_applies(effect, object.zone)
            || !locked_targets.contains(&object.id);
    }
    match &effect.applies_to {
        EffectTarget::Specific(id) => *id != object.id,
        EffectTarget::Source => effect.source != object.id,
        EffectTarget::AllPermanents | EffectTarget::AllCreatures => {
            object.zone != Zone::Battlefield
        }
        EffectTarget::AttachedTo(source_id) => {
            object.zone != Zone::Battlefield
                || objects.get(source_id).is_none_or(|source| {
                    source.attached_to != Some(crate::object::AttachmentTarget::Object(object.id))
                })
        }
        // Both layered matching paths reject these identity fields before
        // anything else, and a continuous filter's source is the effect's.
        // "This creature has flying as long as ..." compiles to one.
        EffectTarget::Filter(filter) => {
            filter.specific.is_some_and(|id| id != object.id)
                || (filter.source && effect.source != object.id)
                // CR 400.11c: an effect applies to a card outside the game
                // only if it specifically refers to cards outside the game.
                // (an object's own characteristic-defining abilities still work).
                || (object.zone == Zone::OutsideGame
                    && !filter.source
                    && effect.source != object.id
                    && filter.zone != Some(Zone::OutsideGame))
                // A filter naming another zone: the layered matcher rejects
                // on the zone before reading anything else. Spells and the
                // filters that take the general matcher are left to it.
                || (object.zone != Zone::Stack
                    && filter.zone.is_some_and(|zone| zone != object.zone)
                    && !filter_requires_layered_clone_fallback(filter))
        }
    }
}

/// Whether any of a layer's effects can apply to `object`. When none can, the
/// order of that layer's effects cannot change `object`, so its CR 613.8
/// dependency baseline (every object's characteristics) and source tracking
/// are skipped. A graveyard card's lookup otherwise recomputed the whole
/// battlefield, including each delirium creature reading that graveyard.
fn layer_effects_may_reach_object(
    layer_effects: &[&ContinuousEffect],
    started_groups: &rustc_hash::FxHashSet<ContinuousEffectGroupId>,
    object: &Object,
    objects: &ObjectMap,
) -> bool {
    layer_effects.iter().any(|effect| {
        continuous_effect_group_started(effect, started_groups)
            || !effect_target_definitely_excludes_object(effect, object, objects)
    })
}

fn effect_target_applies_to_direct(
    effect: &ContinuousEffect,
    object: &Object,
    chars: &CalculatedCharacteristics,
    objects: &ObjectMap,
    game: &crate::game_state::GameState,
    filter_context: &std::cell::OnceCell<crate::target::FilterContext>,
) -> bool {
    if !effect_target_matches_object_direct(effect, object, chars, objects, game, filter_context) {
        return false;
    }
    // A per-recipient condition on an effect without one fixed recipient
    // ("each untapped creature you control gets +0/+2 as long as it's not
    // attacking") is decided here, for each object the effect reaches.
    match &effect.condition {
        Some(condition)
            if !matches!(
                effect.applies_to,
                EffectTarget::AttachedTo(_) | EffectTarget::Source | EffectTarget::Specific(_)
            ) && crate::condition_eval::condition_reads_static_recipient(condition) =>
        {
            continuous_effect_condition_is_active_for_object(effect, game, object.id)
        }
        _ => true,
    }
}

fn characteristics_in_effect_range(
    game: &crate::game_state::GameState,
    effect: &ContinuousEffect,
    id: ObjectId,
    chars: &CalculatedCharacteristics,
) -> bool {
    game.limited_range_of_influence().is_none()
        || game.source_is_exempt_from_range(Some(effect.source))
        || game.player_is_within_range(effect.controller, chars.controller)
        || (chars.card_types.contains(&CardType::Battle)
            && game
                .battle_protector(id)
                .is_some_and(|protector| game.player_is_within_range(effect.controller, protector)))
}

fn effect_target_matches_object_direct(
    effect: &ContinuousEffect,
    object: &Object,
    chars: &CalculatedCharacteristics,
    objects: &ObjectMap,
    game: &crate::game_state::GameState,
    filter_context: &std::cell::OnceCell<crate::target::FilterContext>,
) -> bool {
    // First, check if this is a Resolution effect with locked targets.
    if let EffectSourceType::Resolution { ref locked_targets } = effect.source_type {
        if !locked_targets.contains(&object.id) {
            return false;
        }
        return resolution_effect_zone_applies(effect, object.zone);
    }

    // CR 801.10: under a limited range of influence, an ability can't
    // affect objects controlled by players outside its controller's range.
    // (Resolution effects already locked range-checked targets above.)
    let within_range = || characteristics_in_effect_range(game, effect, object.id, chars);

    // For StaticAbility, CharacteristicDefining, Combat, and Copy effects,
    // check the EffectTarget as normal (they apply dynamically).
    match &effect.applies_to {
        EffectTarget::Specific(id) => *id == object.id,
        EffectTarget::Source => effect.source == object.id,
        EffectTarget::AllPermanents => object.zone == Zone::Battlefield && within_range(),
        EffectTarget::AllCreatures => {
            object.zone == Zone::Battlefield
                && chars.card_types.contains(&CardType::Creature)
                && within_range()
        }
        EffectTarget::Filter(filter) => {
            let context = filter_context
                .get_or_init(|| continuous_filter_context(game, effect.controller, effect.source));
            filter_matches_with_characteristics_in_context(filter, object, chars, game, context)
                && within_range()
        }
        EffectTarget::AttachedTo(source_id) => {
            // The effect applies to whatever permanent the source is attached to
            if let Some(source) = objects.get(source_id) {
                source.attached_to == Some(crate::object::AttachmentTarget::Object(object.id))
                    && object.zone == Zone::Battlefield
            } else {
                false
            }
        }
    }
}

fn resolution_effect_zone_applies(effect: &ContinuousEffect, zone: Zone) -> bool {
    // Name stickers remain on the same card through public-zone changes
    // (CR 123.5); their stored effect is retargeted to its new object identity.
    // Resolution effects can modify spells as well as permanents. Their
    // locked object IDs still prevent them from following ordinary zone changes;
    // resolving permanent spells explicitly retarget them under CR 400.7a.
    matches!(zone, Zone::Battlefield | Zone::Stack)
        || (matches!(effect.modification, Modification::InsertNameWords { .. }) && zone.is_public())
        // A lock made over another zone's cards ("each legendary card in your
        // graveyard gains ...") applies to them there; a zone change makes a
        // new object (CR 400.7), which the lock never names.
        || matches!(&effect.applies_to, EffectTarget::Filter(filter) if filter.zone == Some(zone))
        // A targeted card can receive a resolving effect in any zone (for
        // example, granting embalm in a graveyard). Its exact object identity
        // already prevents the effect from surviving a zone change.
        || matches!(&effect.applies_to, EffectTarget::Specific(_))
}

fn affected_objects_for_effect(
    effect: &ContinuousEffect,
    layer: Layer,
    order: &[ObjectId],
    objects: &ObjectMap,
    chars_by_id: &rustc_hash::FxHashMap<ObjectId, CalculatedCharacteristics>,
    started_groups_by_object: &rustc_hash::FxHashSet<(ContinuousEffectGroupId, ObjectId)>,
    condition_active: bool,
    needs_source_tracking: bool,
    source_active: bool,
    game: &crate::game_state::GameState,
    cache: &mut Vec<EffectApplicabilityCacheEntry>,
) -> Vec<(usize, ObjectId)> {
    if needs_source_tracking && !source_active && effect.group.is_none() {
        return Vec::new();
    }

    let cache_target = effect_applicability_cache_target(effect, layer, needs_source_tracking);
    if let Some(target) = cache_target.as_ref()
        && let Some(entry) = cache
            .iter()
            .find(|entry| entry.controller == effect.controller && entry.target == *target)
    {
        return entry.affected.clone();
    }

    let mut affected = Vec::new();
    // The game and layer inputs do not change while finding one effect's
    // recipients. Source tags/snapshots are identical for every candidate;
    // recipient-dependent conditions are still checked separately below.
    let filter_context = std::cell::OnceCell::new();
    for (idx, &id) in order.iter().enumerate() {
        let group_started =
            continuous_effect_group_started_for_object(effect, id, started_groups_by_object);
        if needs_source_tracking && !group_started && !source_active {
            continue;
        }
        let Some(object) = objects.get(&id) else {
            continue;
        };
        let Some(chars) = chars_by_id.get(&id) else {
            continue;
        };
        if group_started
            || (condition_active
                && effect_target_applies_to_direct(
                    effect,
                    object,
                    chars,
                    objects,
                    game,
                    &filter_context,
                ))
        {
            affected.push((idx, id));
        }
    }

    if let Some(target) = cache_target {
        cache.push(EffectApplicabilityCacheEntry {
            target,
            controller: effect.controller,
            affected: affected.clone(),
        });
    }

    affected
}

fn effect_applicability_cache_target(
    effect: &ContinuousEffect,
    layer: Layer,
    _needs_source_tracking: bool,
) -> Option<EffectApplicabilityCacheTarget> {
    if effect.group.is_some()
        || effect.condition.is_some()
        || effect.duration != Until::Forever
        || !matches!(effect.source_type, EffectSourceType::StaticAbility)
        || !matches!(layer, Layer::Ability | Layer::PowerToughness)
    {
        return None;
    }

    match &effect.applies_to {
        EffectTarget::AllPermanents => Some(EffectApplicabilityCacheTarget::AllPermanents),
        EffectTarget::AllCreatures => Some(EffectApplicabilityCacheTarget::AllCreatures),
        EffectTarget::Filter(filter) if filter_applicability_cacheable(filter, layer) => {
            Some(EffectApplicabilityCacheTarget::Filter(filter.clone()))
        }
        _ => None,
    }
}

fn filter_applicability_cacheable(filter: &ObjectFilter, layer: Layer) -> bool {
    if filter_requires_layered_clone_fallback(filter)
        || filter.source
        || filter.other
        || filter.power_relative_to_source.is_some()
        || filter.shares_creature_type_with_source
        || filter.uses_power_or_toughness_characteristics()
        || !player_filter_option_source_independent(filter.controller.as_ref())
        || !player_filter_option_source_independent(filter.owner.as_ref())
        // Tagged constraints (e.g. "enchanted") resolve relative to the
        // effect's own source; two effects with byte-identical filters can
        // have disjoint subjects, so they must not share a cache entry.
        || !filter.tagged_constraints.is_empty()
        // Choices made for the effect's own source ("the chosen name",
        // CR 702.106d / 607.2d) also differ between byte-identical filters.
        || filter.name.as_deref() == Some("{chosen name}")
        || filter.excluded_name.as_deref() == Some("{chosen name}")
        || filter.chosen_creature_type
        || filter.excluded_chosen_creature_type
        || filter.excluded_any_chosen_creature_type
        || filter.chosen_color
        || filter.chosen_card_type
        || filter.chosen_land_type
    {
        return false;
    }

    if layer == Layer::Ability && filter_reads_ability_characteristics(filter) {
        return false;
    }

    true
}

fn filter_reads_ability_characteristics(filter: &ObjectFilter) -> bool {
    filter.has_tap_activated_ability
        || filter.has_non_mana_activated_ability
        || filter.has_activated_ability
        || filter.min_activated_abilities.is_some()
        || filter.no_abilities
        || !filter.static_abilities.is_empty()
        || !filter.excluded_static_abilities.is_empty()
        || filter.has_cumulative_upkeep.is_some()
        || !filter.ability_markers.is_empty()
        || !filter.excluded_ability_markers.is_empty()
}

fn player_filter_option_source_independent(filter: Option<&PlayerFilter>) -> bool {
    filter.is_none_or(player_filter_source_independent)
}

fn player_filter_source_independent(filter: &PlayerFilter) -> bool {
    match filter {
        PlayerFilter::Any
        | PlayerFilter::You
        | PlayerFilter::NotYou
        | PlayerFilter::Opponent
        | PlayerFilter::Teammate
        | PlayerFilter::PlayerToYourLeft
        | PlayerFilter::OpponentToYourLeft
        | PlayerFilter::Monarch
        | PlayerFilter::PlayerToYourRight
        | PlayerFilter::Active
        | PlayerFilter::Defending
        | PlayerFilter::Attacking
        | PlayerFilter::EffectController
        | PlayerFilter::Specific(_)
        | PlayerFilter::MostLifeTied
        | PlayerFilter::LowestLifeTied
        | PlayerFilter::MostCardsInHand
        | PlayerFilter::CastCardTypeThisTurn(_)
        | PlayerFilter::TurnHistory(_) => true,
        PlayerFilter::CardsInHandAtLeastMoreThanYou { base, .. }
        | PlayerFilter::HasMoreLifeThanYou { base }
        | PlayerFilter::OpponentOf(base)
        | PlayerFilter::PlayerToLeftOf(base)
        | PlayerFilter::MaxSpeed { base, .. }
        | PlayerFilter::LostLifeThisTurn { base } => player_filter_source_independent(base),
        // The comparison reads the current battlefield and may contain
        // source-relative object constraints, so it is never safe to share an
        // applicability cache entry across effects.
        PlayerFilter::OpponentWithMoreControlledObjectsThan { .. }
        | PlayerFilter::ControlsMost { .. }
        | PlayerFilter::ControlsFewestTied { .. } | PlayerFilter::OwnsMatchingObject { .. } | PlayerFilter::ControlsMatchingObject { .. } | PlayerFilter::WithMatchingAttachments { .. } | PlayerFilter::MostLifeTiedAmong { .. } | PlayerFilter::QuantityGreaterThanPlayer { .. } => false,
        PlayerFilter::Excluding { base, excluded } => {
            player_filter_source_independent(base) && player_filter_source_independent(excluded)
        }
        PlayerFilter::DamagedPlayer
        | PlayerFilter::AttackedBySourceThisTurn
        | PlayerFilter::WasDealtDamageBySourceThisGame { .. }
        | PlayerFilter::WasDealtCombatDamageBySourcesThisGame { .. }
        | PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn { .. }
        | PlayerFilter::ChosenPlayer
        | PlayerFilter::TaggedPlayer(_)
        | PlayerFilter::IteratedPlayer
        | PlayerFilter::TargetPlayerOrControllerOfTarget
        | PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(_)
        | PlayerFilter::Target(_)
        | PlayerFilter::AliasedTarget(_)
        | PlayerFilter::ControllerOf(_)
        | PlayerFilter::OwnerOf(_)
        | PlayerFilter::AliasedOwnerOf(_)
        | PlayerFilter::AliasedControllerOf(_) => false,
    }
}

fn continuous_effect_duration_is_active(
    effect: &ContinuousEffect,
    game: &crate::game_state::GameState,
) -> bool {
    let _tap_reads = game.derived_tap_read_scope();
    match effect.duration {
        Until::ObjectIsCast {
            ref object,
            from_zone,
        } => continuous_duration_object_id(object)
            .is_some_and(|object| !game.object_completed_cast_from(object, from_zone)),
        Until::YourNextTurn => {
            !(game.turn.turn_number > effect.expires_end_of_turn
                && game.is_active_player(effect.controller))
        }
        Until::APlayerPlaneswalks { planeswalks_observed } =>
            game.planeswalk_count().unwrap_or_default() == planeswalks_observed,
        Until::AnyPlayerCastsCreatureSpell {
            creature_spells_observed,
        } => creature_spells_cast_this_game(game) == creature_spells_observed,
        Until::EndOfTurnOrAnyPlayerRolls {
            result,
            matching_rolls_observed,
        } => {
            game.turn.turn_number <= effect.expires_end_of_turn
                && game
                    .turn_store
                    .turn_history
                    .die_rolls_this_turn
                    .values()
                    .flatten()
                    .filter(|rolled| **rolled == result)
                    .count() as u32
                    == matching_rolls_observed
        }
        Until::YourNextTurnEnd => game.turn.turn_number <= effect.expires_end_of_turn,
        // `expires_end_of_turn` holds the turn whose end step ends the
        // effect; it ends as that end step begins.
        Until::NextEndStep | Until::YourNextEndStep => {
            game.turn.turn_number < effect.expires_end_of_turn
                || (game.turn.turn_number == effect.expires_end_of_turn
                    && !matches!(game.turn.phase, crate::game_state::Phase::Ending))
        }
        // Removed by mark_upkeep_began before the next actual upkeep's
        // triggers. A skipped upkeep never reaches that boundary.
        Until::YourNextUpkeep => true,
        Until::YourNextUpkeepEnd => {
            effect.expires_end_of_turn == u32::MAX
                || (game.turn.turn_number == effect.expires_end_of_turn
                    && game.is_active_player(effect.controller)
                    && game.turn.step == Some(crate::game_state::Step::Upkeep))
        }
        Until::ThisLeavesTheBattlefield => game
            .object(effect.source)
            .is_some_and(|obj| obj.zone == Zone::Battlefield),
        Until::SourceUntaps => game
            .object(effect.source)
            .is_some_and(|obj| obj.zone == Zone::Battlefield && game.is_tapped(effect.source)),
        Until::YouStopControllingThis => {
            // CR 611.2b: once "for as long as you control this" has ended it
            // doesn't begin again when control returns. CR 702.26d/f: a
            // phased-out source is treated as though it doesn't exist, so the
            // duration ends when it phases out.
            let manager = &game.effect_store.continuous_effects;
            if manager.latched_duration_is_expired(effect.id) {
                return false;
            }
            // The source-controller query can revisit this duration through
            // another control effect in the same layer.
            let Some(_guard) = DurationPredicateEvaluationGuard::enter(effect.id) else {
                return true;
            };
            let active = continuous_duration_object_is_visible(game, effect.source)
                && game
                    .current_controller_excluding_change_effect(effect.source, effect.registration_id)
                    .is_some_and(|controller| controller == effect.controller);
            if !active {
                manager.expire_latched_duration(effect.id);
            }
            active
        }
        Until::ForAsLongAs(ref predicate) => {
            let manager = &game.effect_store.continuous_effects;
            if manager.latched_duration_is_expired(effect.id) {
                return false;
            }
            let Some(_guard) = DurationPredicateEvaluationGuard::enter(effect.id) else {
                return true;
            };
            let active = continuous_duration_predicate_matches_excluding(predicate, game, effect.registration_id);
            if !active {
                manager.expire_latched_duration(effect.id);
            }
            active
        }
        _ => true,
    }
}

fn continuous_duration_object_id(
    reference: &ironsmith_core::ContinuousDurationObject,
) -> Option<ObjectId> {
    match reference {
        ironsmith_core::ContinuousDurationObject::Specific(id) => Some(*id),
        _ => None,
    }
}

fn continuous_duration_player_id(
    reference: &ironsmith_core::ContinuousDurationPlayer,
) -> Option<PlayerId> {
    match reference {
        ironsmith_core::ContinuousDurationPlayer::Specific(id) => Some(*id),
        _ => None,
    }
}

fn continuous_duration_object_is_visible(
    game: &crate::game_state::GameState,
    id: ObjectId,
) -> bool {
    game.object(id)
        .is_some_and(|object| object.zone == Zone::Battlefield)
        && !game.is_phased_out(id)
}

pub(crate) fn continuous_duration_predicate_matches(
    predicate: &ironsmith_core::ContinuousDurationPredicate,
    game: &crate::game_state::GameState,
) -> bool {
    continuous_duration_predicate_matches_excluding(predicate, game, None)
}

fn continuous_duration_predicate_matches_excluding(
    predicate: &ironsmith_core::ContinuousDurationPredicate,
    game: &crate::game_state::GameState,
    skipped_effect: Option<ContinuousEffectId>,
) -> bool {
    let _tap_reads = game.derived_tap_read_scope();
    use ironsmith_core::ContinuousDurationPredicate as Predicate;

    match predicate {
        Predicate::All(predicates) => predicates
            .iter()
            .all(|predicate| continuous_duration_predicate_matches_excluding(predicate, game, skipped_effect)),
        Predicate::ObjectOnBattlefield(object) => continuous_duration_object_id(object)
            .is_some_and(|id| continuous_duration_object_is_visible(game, id)),
        Predicate::ObjectInZone { object, zone } => continuous_duration_object_id(object)
            .and_then(|id| game.object(id))
            .is_some_and(|object| object.zone == *zone),
        Predicate::ObjectTapped(object) => {
            continuous_duration_object_id(object).is_some_and(|id| {
                continuous_duration_object_is_visible(game, id) && game.is_tapped(id)
            })
        }
        Predicate::ObjectControlledBy { object, player } => continuous_duration_object_id(object)
            .zip(continuous_duration_player_id(player))
            .is_some_and(|(object, player)| game.current_controller_excluding_change_effect(object, skipped_effect) == Some(player)),
        Predicate::ObjectHasCounter {
            object,
            counter_type,
            minimum,
        } => continuous_duration_object_id(object).is_some_and(|id| {
            continuous_duration_object_is_visible(game, id)
                && game
                    .object(id)
                    .and_then(|object| object.counters.get(counter_type).copied())
                    .unwrap_or(0)
                    >= *minimum
        }),
        Predicate::ObjectAttachedTo {
            attachment,
            attached_to,
        } => continuous_duration_object_id(attachment)
            .zip(continuous_duration_object_id(attached_to))
            .is_some_and(|(attachment, attached_to)| {
                continuous_duration_object_is_visible(game, attachment)
                    && continuous_duration_object_is_visible(game, attached_to)
                    && game.object(attachment).is_some_and(|object| {
                        object.attached_to
                            == Some(crate::object::AttachmentTarget::Object(attached_to))
                    })
            }),
        // Not a battlefield-visibility test: an "as this enters" copy begins
        // while the permanent is still entering, and only turning it face
        // down ends the duration (a zone change makes it a new object).
        Predicate::ObjectFaceUp(object) => continuous_duration_object_id(object)
            .is_some_and(|id| game.object(id).is_some() && !game.is_face_down(id)),
        Predicate::ObjectIsEnchanted(object) => {
            continuous_duration_object_id(object).is_some_and(|enchanted| {
                continuous_duration_object_is_visible(game, enchanted)
                    && game.battlefield.iter().copied().any(|attachment| {
                        continuous_duration_object_is_visible(game, attachment)
                            && game.object(attachment).is_some_and(|object| {
                                object.attached_to
                                    == Some(crate::object::AttachmentTarget::Object(enchanted))
                            })
                            && game.current_has_subtype(attachment, Subtype::Aura)
                    })
            })
        }
        Predicate::PlayerIsMonarch(player) => {
            continuous_duration_player_id(player).is_some_and(|player| game.is_monarch(player))
        }
        Predicate::ObjectPowerAtMostObject { lesser, greater } => {
            continuous_duration_object_id(lesser)
                .zip(continuous_duration_object_id(greater))
                .is_some_and(|(lesser, greater)| {
                    if !continuous_duration_object_is_visible(game, lesser)
                        || !continuous_duration_object_is_visible(game, greater)
                    {
                        return false;
                    }
                    // A duration may be tested in the control layer, before
                    // power modifications have been applied. Evaluate a full
                    // independent view rather than consuming that partial
                    // layer frame. The duration guard above bounds re-entry.
                    let independent;
                    let view = if characteristics_calculation_in_progress(game, lesser)
                        || characteristics_calculation_in_progress(game, greater)
                    {
                        independent = game.clone();
                        &independent
                    } else {
                        game
                    };
                    // Both objects are present. A noncreature has no power,
                    // so its value in this comparison is zero (CR 107.2).
                    view.calculated_power(lesser).unwrap_or(0)
                        <= view.calculated_power(greater).unwrap_or(0)
                })
        }
    }
}

/// Canonical filter matching for layer/dependency paths that need calculated characteristics
/// without recursively requesting calculated P/T.
pub(crate) fn filter_matches_with_characteristics(
    filter: &ObjectFilter,
    object: &Object,
    chars: &CalculatedCharacteristics,
    game: &crate::game_state::GameState,
    effect_controller: PlayerId,
    effect_source: ObjectId,
) -> bool {
    let filter_ctx = continuous_filter_context(game, effect_controller, effect_source);
    filter_matches_with_characteristics_in_context(filter, object, chars, game, &filter_ctx)
}

/// [`filter_matches_with_characteristics`] with a caller-built filter
/// context (for example one binding "it" to the object being modified).
pub(crate) fn filter_matches_with_characteristics_in_context(
    filter: &ObjectFilter,
    object: &Object,
    chars: &CalculatedCharacteristics,
    game: &crate::game_state::GameState,
    filter_ctx: &crate::target::FilterContext,
) -> bool {
    // Keep alternatives on this same layered view. Delegating the union
    // to a structural object match would use printed values for base P/T.
    if filter.any_of.iter().any(|branch| {
        (branch.power.is_some() && branch.power_reference == crate::filter::PtReference::Base)
            || (branch.toughness.is_some() && branch.toughness_reference == crate::filter::PtReference::Base)
    }) {
        let mut common = filter.clone();
        let alternatives = std::mem::take(&mut common.any_of);
        return filter_matches_with_characteristics_in_context(&common, object, chars, game, filter_ctx)
            && alternatives.iter().any(|branch| {
                filter_matches_with_characteristics_in_context(branch, object, chars, game, filter_ctx)
            });
    }
    match filter_matches_layered_fast(filter, object, chars, game, filter_ctx) {
        Some(true) => {}
        Some(false) => return false,
        None => {
            let mut adjusted_object = object.clone();
            adjusted_object.name = chars.name.to_string().into();
            adjusted_object.card_types = chars.card_types.clone();
            adjusted_object.subtypes = chars.subtypes.clone();
            adjusted_object.supertypes = chars.supertypes.clone();
            adjusted_object.color_override = Some(chars.colors);
            adjusted_object.mana_cost = chars.mana_cost.clone();
            // Copy/face-down layers remove the original linked-face value.
            // Retain baseline linked data only while it remains in this view.
            if chars.linked_face_mana_value.is_none() {
                adjusted_object.linked_face_mana_cost = None;
            }
            // Ability-dependent filter fields must see layered abilities here
            // too, or this fallback diverges from the layered fast path.
            adjusted_object.abilities = chars.abilities.shared();

            let structural_filter: std::borrow::Cow<'_, ObjectFilter> = if filter.power.is_none()
                && filter.toughness.is_none()
                && filter.power_relative_to_source.is_none()
                && filter.power_toughness_relation.is_none()
            {
                std::borrow::Cow::Borrowed(filter)
            } else {
                let mut cloned = filter.clone();
                cloned.power = None;
                cloned.toughness = None;
                cloned.power_relative_to_source = None;
                cloned.power_toughness_relation = None;
                std::borrow::Cow::Owned(cloned)
            };

            if !structural_filter.matches_non_recursive(&adjusted_object, &filter_ctx, game) {
                return false;
            }
        }
    }

    if let Some(power_cmp) = &filter.power {
        let power = match filter.power_reference {
            crate::filter::PtReference::Effective => chars.power,
            crate::filter::PtReference::Base => chars.base_power,
        };
        let Some(power) = power else {
            return false;
        };
        if !power_cmp.satisfies(power) {
            return false;
        }
    }

    if let Some(toughness_cmp) = &filter.toughness {
        let toughness = match filter.toughness_reference {
            crate::filter::PtReference::Effective => chars.toughness,
            crate::filter::PtReference::Base => chars.base_toughness,
        };
        let Some(toughness) = toughness else {
            return false;
        };
        if !toughness_cmp.satisfies(toughness) {
            return false;
        }
    }

    if let Some(relation) = filter.power_relative_to_source {
        let Some(candidate_power) = chars.power else {
            return false;
        };
        let Some(source_obj) = filter_ctx.source.and_then(|id| game.object(id)) else {
            return false;
        };
        let Some(source_power) = source_obj.power() else {
            return false;
        };
        match relation {
            crate::filter::SourcePowerRelation::LessThanSource => {
                if candidate_power >= source_power {
                    return false;
                }
            }
        }
    }

    if let Some(relation) = filter.power_toughness_relation {
        let (Some(power), Some(toughness)) = (chars.power, chars.toughness) else {
            return false;
        };
        match relation {
            crate::filter::PowerToughnessRelation::PowerGreaterThanToughness => {
                if power <= toughness {
                    return false;
                }
            }
            crate::filter::PowerToughnessRelation::ToughnessGreaterThanPower => {
                if toughness <= power {
                    return false;
                }
            }
            crate::filter::PowerToughnessRelation::NotEqual => {
                if power == toughness {
                    return false;
                }
            }
        }
    }

    true
}

fn filter_matches_layered_fast(
    filter: &ObjectFilter,
    object: &Object,
    chars: &CalculatedCharacteristics,
    game: &crate::game_state::GameState,
    filter_ctx: &crate::target::FilterContext,
) -> Option<bool> {
    if object.zone == Zone::Stack || filter_requires_layered_clone_fallback(filter) {
        return None;
    }

    if let Some(id) = filter.specific
        && object.id != id
    {
        return Some(false);
    }
    if filter.excluded_specific == Some(object.id) {
        return Some(false);
    }
    if filter.source
        && filter_ctx
            .source
            .is_none_or(|source_id| object.id != source_id)
    {
        return Some(false);
    }
    if let Some(zone) = filter.zone
        && object.zone != zone
    {
        return Some(false);
    }
    if let Some(controller_filter) = &filter.controller
        && !controller_filter.matches_player(chars.controller, filter_ctx)
    {
        return Some(false);
    }
    if let Some(owner_filter) = &filter.owner
        && !owner_filter.matches_player(object.owner, filter_ctx)
    {
        return Some(false);
    }

    if filter.type_or_subtype_union {
        let type_match = !filter.card_types.is_empty()
            && filter
                .card_types
                .iter()
                .any(|card_type| chars.card_types.contains(card_type));
        let subtype_match = !filter.subtypes.is_empty()
            && filter
                .subtypes
                .iter()
                .any(|subtype| layered_matches_subtype(object, chars, *subtype, game));
        if (!filter.card_types.is_empty() || !filter.subtypes.is_empty())
            && !(type_match || subtype_match)
        {
            return Some(false);
        }
    } else {
        if !filter.card_types.is_empty()
            && !filter
                .card_types
                .iter()
                .any(|card_type| chars.card_types.contains(card_type))
        {
            return Some(false);
        }
        if !filter.subtypes.is_empty()
            && !filter
                .subtypes
                .iter()
                .any(|subtype| layered_matches_subtype(object, chars, *subtype, game))
        {
            return Some(false);
        }
    }

    if !filter.all_card_types.is_empty()
        && !filter
            .all_card_types
            .iter()
            .all(|card_type| chars.card_types.contains(card_type))
    {
        return Some(false);
    }
    if filter
        .excluded_card_types
        .iter()
        .any(|card_type| chars.card_types.contains(card_type))
    {
        return Some(false);
    }
    if filter
        .excluded_subtypes
        .iter()
        .any(|subtype| layered_matches_subtype(object, chars, *subtype, game))
    {
        return Some(false);
    }
    if !filter.supertypes.is_empty()
        && !filter
            .supertypes
            .iter()
            .any(|supertype| chars.supertypes.contains(supertype))
    {
        return Some(false);
    }
    if filter
        .excluded_supertypes
        .iter()
        .any(|supertype| chars.supertypes.contains(supertype))
    {
        return Some(false);
    }

    if let Some(required_colors) = &filter.colors
        && required_colors.intersection(chars.colors).is_empty()
    {
        return Some(false);
    }
    if let Some(required_colors) = filter.required_colors
        && !chars.colors.contains_all(required_colors)
    {
        return Some(false);
    }
    if !filter.excluded_colors.is_empty()
        && !filter.excluded_colors.intersection(chars.colors).is_empty()
    {
        return Some(false);
    }
    if filter.colorless && !chars.colors.is_empty() {
        return Some(false);
    }
    if filter.multicolored && chars.colors.count() < 2 {
        return Some(false);
    }
    if filter.monocolored && chars.colors.count() != 1 {
        return Some(false);
    }
    if let Some(require_all_colors) = filter.all_colors {
        let is_all_colors = chars.colors.count() == 5;
        if require_all_colors != is_all_colors {
            return Some(false);
        }
    }
    if let Some(require_exactly_two_colors) = filter.exactly_two_colors {
        let is_exactly_two = chars.colors.count() == 2;
        if require_exactly_two_colors != is_exactly_two {
            return Some(false);
        }
    }
    if let Some(color_count_cmp) = &filter.color_count
        && !color_count_cmp.satisfies_with_context(
            chars.colors.count() as i32,
            game,
            filter_ctx,
            None,
        )
    {
        return Some(false);
    }

    if let Some(comparison) = &filter.creature_type_count {
        let count = chars
            .subtypes
            .iter()
            .enumerate()
            .filter(|(index, subtype)| {
                subtype.is_creature_type() && !chars.subtypes[..*index].contains(subtype)
            })
            .count() as i32;
        if !comparison.satisfies_with_context(count, game, filter_ctx, None) {
            return Some(false);
        }
    }

    if let Some(comparison) = &filter.card_type_count {
        let count = chars
            .card_types
            .iter()
            .enumerate()
            .filter(|(index, card_type)| !chars.card_types[..*index].contains(card_type))
            .count() as i32;
        if !comparison.satisfies_with_context(count, game, filter_ctx, None) {
            return Some(false);
        }
    }

    let is_historic = chars.card_types.contains(&CardType::Artifact)
        || chars.supertypes.contains(&Supertype::Legendary)
        || chars.subtypes.contains(&Subtype::Saga);
    if filter.historic && !is_historic {
        return Some(false);
    }
    if filter.nonhistoric && is_historic {
        return Some(false);
    }
    if filter.token && object.kind != crate::object::ObjectKind::Token {
        return Some(false);
    }
    if filter.nontoken && object.kind == crate::object::ObjectKind::Token {
        return Some(false);
    }
    if let Some(require_face_down) = filter.face_down
        && game.is_face_down(object.id) != require_face_down
    {
        return Some(false);
    }
    if filter.foretold && !game.is_foretold(object.id) {
        return Some(false);
    }
    if filter.warped && !game.is_warped(object.id) {
        return Some(false);
    }
    if filter.other
        && filter_ctx.target_objects.is_empty()
        && let Some(source_id) = filter_ctx.source
        && object.id == source_id
    {
        return Some(false);
    }
    if filter.other
        && filter_ctx
            .target_objects
            .iter()
            .any(|target| target.object_id == object.id || target.stable_id == object.stable_id)
    {
        return Some(false);
    }
    if filter.is_target_object
        && !filter_ctx
            .target_objects
            .iter()
            .any(|target| target.object_id == object.id || target.stable_id == object.stable_id)
    {
        return Some(false);
    }
    // Read tapped state only for a filter that asks: an unconditional read
    // would make every layer calculation observe taps.
    if (filter.tapped || filter.untapped) && {
        let is_tapped = game.is_tapped(object.id);
        (filter.tapped && !is_tapped) || (filter.untapped && is_tapped)
    } {
        return Some(false);
    }
    if let Some(mana_value_cmp) = &filter.mana_value {
        let mana_value = crate::filter::calculated_mana_value_for_filter(object, chars);
        if !mana_value_cmp.satisfies_with_context(mana_value, game, filter_ctx, None) {
            return Some(false);
        }
    }
    if !crate::filter::mana_cost_matches_filter(filter, chars.mana_cost.as_deref(), true) {
        return Some(false);
    }
    if let Some(sticker) = filter.sticker
        && game.sticker_count_on_object(object.id, sticker, None) == 0
    {
        return Some(false);
    }

    let layered = LayeredSubject { object, chars };
    Some(filter.matches_layered_tail(&layered, filter_ctx, game))
}

pub(crate) fn filter_requires_layered_clone_fallback_for_dependency(filter: &ObjectFilter) -> bool {
    filter_requires_layered_clone_fallback(filter)
}

#[inline]
fn filter_requires_layered_clone_fallback(filter: &ObjectFilter) -> bool {
    filter.layered_clone_fallback_cached(filter_requires_layered_clone_fallback_fields)
}

fn filter_requires_layered_clone_fallback_fields(
    filter: &ironsmith_core::filter_model::ObjectFilterFields,
) -> bool {
    filter.cast_by.is_some()
        || !filter.characteristic_relations.is_empty()
        || filter.cast_this_turn
        || filter.first_spell_cast_each_turn
        || filter.spell_cast_ordinal_each_turn.is_some()
        || filter.spell_cast_minimum_each_turn.is_some()
        || filter.mana_from_source_spent_to_cast.is_some()
        || filter.single_graveyard
        || filter.targets_player.is_some()
        || filter.targets_object.is_some()
        || filter.targets_any_of
        || filter.stack_kind.is_some()
        || filter.zone == Some(Zone::Stack)
        || filter.target_count.is_some()
        || filter.target_set_same_controller
        || filter.target_set_different_controllers
        || filter.target_set_shared_creature_type
        || filter.target_set_equal_metric.is_some()
        || filter.target_set_aggregate_constraint.is_some()
        || filter.targets_only_player.is_some()
        || filter.targets_only_object.is_some()
        || filter.targets_only_any_of
        || filter.could_be_targeted_by.is_some()
        || filter.chosen_color
        || filter.colors_chosen_while_drafting_named.is_some()
        || filter.name_noted_while_drafting_named.is_some()
        || filter.creature_types_noted_while_drafting_named.is_some()
        || filter.exiled_with_cards_named.is_some()
        || filter.sector.is_some()
        || filter.chosen_land_type
        || filter.chosen_creature_type
        || filter.chosen_card_type
        || filter.excluded_chosen_creature_type
        || filter.excluded_any_chosen_creature_type
        || filter.sticker.is_some()
        || filter.modified
        || filter.ring_bearer
        || filter.prepared
        || filter.attacking
        || filter.attacked_this_turn
        || filter.attacked_player_this_turn.is_some()
        || filter.was_blocked_this_turn
        || filter.didnt_attack_this_turn
        || filter.attacked_during_controllers_last_turn
        || filter.could_have_attacked_this_turn
        || filter
            .attacking_player_or_planeswalker_controlled_by
            .is_some()
        || filter.protected_by.is_some()
        || filter.nonattacking
        || filter.enlist_eligible
        || filter.blocking
        || filter.nonblocking
        || filter.blocked
        || filter.blocked_by.is_some()
        || filter.blocked_by_source
        || filter.crewed_by_source_this_turn
        || filter.tapped_to_pay_for_source_abilities_this_turn
        || filter.blocked_or_was_blocked_by_this_turn.is_some()
        || filter.attached_to_object.is_some()
        || filter.unblocked
        || filter.is_target_object
        || filter.in_combat_with_source
        || filter.attacking_same_defender_as_source
        || filter.could_be_enchanted_by_source
        || filter.in_combat_with.is_some()
        || filter.entered_since_your_last_turn_ended
        || filter.controlled_continuously_since_turn_began.is_some()
        || filter.didnt_enter_battlefield_this_turn
        || filter.entered_battlefield_this_turn
        || filter.entered_battlefield_controller.is_some()
        || filter.turned_face_up_this_turn
        || filter.entered_graveyard_this_turn
        || filter.entered_graveyard_from_battlefield_this_turn
        || filter.entered_graveyard_from_library_this_turn
        || filter.entered_graveyard_not_from_battlefield_this_turn
        || filter.not_put_into_graveyard_this_combat
        || filter.milled_into_graveyard_this_turn
        || filter.surveilled_this_turn
        || filter.fought_this_turn
        || filter.counters_put_on_this_turn.is_some()
        || filter.counter_source_history.is_some()
        || filter.assimilated_with_source
        || filter.discarded_or_cycled_this_turn_by.is_some()
        || filter.was_dealt_damage_this_turn
        || filter.dealt_damage_this_turn
        || filter.dealt_damage_by_source_this_turn.is_some()
        || filter.was_dealt_damage_by_source_this_game
        || filter.dealt_damage_to_player_this_turn.is_some()
        || filter.drawn_this_turn
        || filter.last_drawn_this_turn.is_some()
        || filter.power_parity.is_some()
        || filter.power_greater_than_base_power
        || filter.power_comparison_to_base.is_some()
        || filter.total_power_toughness.is_some()
        || filter.mana_value_parity.is_some()
        || filter.mana_value_eq_counters_on_source.is_some()
        || filter.total_counters_parity.is_some()
        || filter.distinct_names
        || filter.distinct_mana_values
        || filter.distinct_powers
        || filter.distinct_creature_types
        || filter.shares_land_type
        || filter.shares_name
        || filter.shares_color
        || filter.shares_card_type
        || filter.one_per_card_type
        || !filter.any_of.is_empty()
        || filter.source_surface.is_some()
        // Status and history predicates the layered fast path does not read
        // must take the full matcher, or a layered count silently ignores
        // them (Mutagen Connoisseur counted every permanent as transformed).
        || filter.transformed
        || filter.suspected
        || filter.goaded
        || filter.renowned
        || filter.double_faced
        || !filter.all_subtypes.is_empty()
        || !filter.custom_statuses.is_empty()
        || !filter.excluded_custom_statuses.is_empty()
        || !filter.excluded_rules.is_empty()
        || filter.named_tap_payment.is_some()
        || filter.text_added_from_source
        || filter.text_added_from_stable.is_some()
        || filter.has_basic_land_type
        || filter.has_nonbasic_land_type
        || filter.linked_from_source.is_some()
        || filter.created_with_source
        || filter.put_onto_battlefield_with_source
        || filter.ability_activated_this_turn
        || filter.blocked_this_turn
        || filter.blocked_source_this_turn
        || filter.attacking_alone
        || filter.blocking_alone
        || filter.attacking_player_only
        || filter.attacking_battle
        || filter.attacking_planeswalker
        || filter.physical_card
        || filter.not_cast
        || filter.spell_copy
}

fn layered_matches_subtype(
    object: &Object,
    chars: &CalculatedCharacteristics,
    subtype: Subtype,
    game: &crate::game_state::GameState,
) -> bool {
    chars.subtypes.contains(&subtype)
        || (subtype == Subtype::Adventure
            && game
                .linked_face_definition_by_name_or_id(
                    object.other_face_name.as_deref(),
                    object.other_face,
                )
                .is_some_and(|definition| definition.card.subtypes.contains(&Subtype::Adventure)))
}

fn bind_effect_controller_in_player_filter(
    filter: &PlayerFilter,
    effect_controller: PlayerId,
) -> PlayerFilter {
    match filter {
        PlayerFilter::EffectController => PlayerFilter::Specific(effect_controller),
        PlayerFilter::Target(inner) => PlayerFilter::Target(Box::new(
            bind_effect_controller_in_player_filter(inner, effect_controller),
        )),
        PlayerFilter::AliasedTarget(inner) => PlayerFilter::AliasedTarget(Box::new(
            bind_effect_controller_in_player_filter(inner, effect_controller),
        )),
        PlayerFilter::Excluding { base, excluded } => PlayerFilter::Excluding {
            base: Box::new(bind_effect_controller_in_player_filter(
                base,
                effect_controller,
            )),
            excluded: Box::new(bind_effect_controller_in_player_filter(
                excluded,
                effect_controller,
            )),
        },
        other => other.clone(),
    }
}

fn bind_effect_controller_in_trigger(
    trigger: &crate::triggers::Trigger,
    effect_controller: PlayerId,
) -> crate::triggers::Trigger {
    if let Some(damage_trigger) = trigger.downcast_ref::<crate::triggers::ThisDealsDamageTrigger>()
    {
        let mut bound = damage_trigger.clone();
        if let Some(player_filter) = &damage_trigger.damaged_player {
            bound.damaged_player = Some(bind_effect_controller_in_player_filter(
                player_filter,
                effect_controller,
            ));
        }
        return crate::triggers::Trigger::new(bound);
    }

    trigger.clone()
}

pub(crate) fn bind_effect_controller_in_ability(ability: &Ability, effect_controller: PlayerId) -> Ability {
    let mut bound = ability.clone();
    if let AbilityKind::Triggered(triggered) = &mut bound.kind {
        triggered.trigger =
            bind_effect_controller_in_trigger(&triggered.trigger, effect_controller);
    }
    bound
}

fn push_granted_complete_ability(chars: &mut CalculatedCharacteristics, ability: Ability) {
    if let AbilityKind::Static(keyword) = &ability.kind {
        if let Some(variants) = keyword.individual_color_variants(chars.colors) {
            for variant in variants {
                let mut granted = ability.clone();
                granted.kind = AbilityKind::Static(variant.clone());
                chars.abilities.push(granted);
                chars.static_abilities.push(variant.clone());
            }
            return;
        }
        chars.static_abilities.push(keyword.clone());
    }
    chars.abilities.push(ability);
}

fn push_granted_static_ability(chars: &mut CalculatedCharacteristics, ability: StaticAbility) {
    push_granted_complete_ability(chars, Ability::static_ability(ability));
}

fn push_static_ability_once(chars: &mut CalculatedCharacteristics, ability: StaticAbility) {
    let instance_id = ability.instance_id();
    if !chars.abilities.iter().any(|runtime_ability| {
        matches!(
            &runtime_ability.kind,
            AbilityKind::Static(existing) if existing.instance_id() == instance_id
        )
    }) {
        chars
            .abilities
            .push(Ability::static_ability(ability.clone()));
    }
    if !chars
        .static_abilities
        .iter()
        .any(|existing| existing.instance_id() == instance_id)
    {
        chars.static_abilities.push(ability);
    }
}

fn static_ability_is_concrete_copy_variant(ability: &StaticAbility) -> bool {
    if ability.id() == crate::static_abilities::StaticAbilityId::CopyStaticAbilityVariants {
        return false;
    }
    let Some(model) = ability.compiled_model() else {
        return true;
    };
    if !matches!(&model.payload, ironsmith_core::StaticAbilityPayload::None) {
        return true;
    }
    StaticAbility::from_compiler_model_parts(model.id, model.label.clone()).is_ok()
}

pub(crate) fn static_ability_matches_variant_selector(
    ability: &StaticAbility,
    selector: ironsmith_core::StaticAbilityVariantSelector,
) -> bool {
    if !static_ability_is_concrete_copy_variant(ability) {
        return false;
    }
    match selector {
        ironsmith_core::StaticAbilityVariantSelector::Any(id) => ability.id() == id
            || (id == crate::static_abilities::StaticAbilityId::Trample
                && ability.id() == crate::static_abilities::StaticAbilityId::TrampleOverPlaneswalkers),
        ironsmith_core::StaticAbilityVariantSelector::ProtectionFromColor => {
            if ability.id() != crate::static_abilities::StaticAbilityId::Protection {
                return false;
            }
            match ability.protection_from() {
                Some(crate::ability::ProtectionFrom::Color(colors)) => !colors.is_empty(),
                Some(crate::ability::ProtectionFrom::AllColors
                    | crate::ability::ProtectionFrom::OwnColors
                    | crate::ability::ProtectionFrom::ColorsAmong { .. }) => true,
                _ => false,
            }
        }
    }
}

/// CR 702.1c grants each distinct variant once per instruction. Two
/// printings can have the same variant, while text changes can give two
/// copies of one printing different variants without changing instance IDs.
pub(crate) fn select_distinct_static_variant(
    ability: &StaticAbility,
    selectors: &[ironsmith_core::StaticAbilityVariantSelector],
    selected: &mut Vec<StaticAbility>,
) -> bool {
    if !selectors
        .iter()
        .any(|&selector| static_ability_matches_variant_selector(ability, selector))
        || selected.contains(ability)
    {
        return false;
    }
    selected.push(ability.clone());
    true
}

#[allow(clippy::too_many_arguments)]
fn copy_static_ability_variants_into(
    chars: &mut CalculatedCharacteristics,
    filter: &ObjectFilter,
    selectors: &[ironsmith_core::StaticAbilityVariantSelector],
    copy_all: bool,
    excluded_ability_designations: &[String],
    exclude_source_id: bool,
    object: &Object,
    objects: &ObjectMap,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
    effect: &ContinuousEffect,
) {
    // Deduplicate variants inside this instruction only. Independent copy
    // effects must each materialize their own borrowed ability occurrence.
    let mut seen_variants = Vec::new();
    let mut candidate_ids: Vec<_> = objects.keys().copied().collect();
    candidate_ids.sort();

    for candidate_id in candidate_ids {
        let Some(candidate) = objects.get(&candidate_id) else {
            continue;
        };
        if exclude_source_id && candidate.id == object.id {
            continue;
        }
        let Some(candidate_chars) = calculate_characteristics_with_effects_simple(
            candidate.id,
            objects,
            effects,
            battlefield,
            commanders,
            game,
        ) else {
            continue;
        };
        if !characteristics_in_effect_range(game, effect, candidate.id, &candidate_chars) {
            continue;
        }
        if !filter_matches_with_characteristics(
            filter,
            candidate,
            &candidate_chars,
            game,
            effect.controller,
            effect.source,
        ) {
            continue;
        }

        for (slot, runtime_ability) in candidate_chars.abilities.iter().enumerate() {
            let AbilityKind::Static(ability) = &runtime_ability.kind else {
                continue;
            };
            if excluded_ability_designations
                .iter()
                .any(|name| runtime_ability.has_designation(name))
            {
                continue;
            }
            ability.visit_borrowed_variants(game, candidate.id, |variant| {
                if !copy_all
                    && !select_distinct_static_variant(variant, selectors, &mut seen_variants)
                {
                    return;
                }
                let origin = candidate_chars
                    .abilities
                    .origin(slot)
                    .expect("copied static variant retains its paired donor origin");
                let mut borrowed = runtime_ability.clone();
                borrowed.kind = AbilityKind::Static(variant.clone());
                chars.abilities.push_with_origin(
                    borrowed,
                    AbilityOrigin::Borrowed {
                        effect: effect.into(),
                        source: candidate.id,
                        origin: Box::new(origin.clone()),
                    },
                );
                chars.static_abilities.push(variant.clone());
            });
        }
    }
}

/// Runtime abilities contain erased trigger/effect payloads whose derived
/// `PartialEq` is intentionally conservative across cloned trait objects.
/// Layer-six loss effects still need structural matching against the cloned
/// executable ability used by the corresponding grant.
fn object_abilities_match(candidate: &Ability, template: &Ability) -> bool {
    match (&candidate.kind, &template.kind) {
        (AbilityKind::Static(candidate), AbilityKind::Static(template)) => candidate == template,
        _ => crate::ability_program_identity::abilities_match(candidate, template),
    }
}

/// CR 702.22h makes losing banding also remove every "bands with other"
/// ability. Treat that rule as part of layer-six ability-loss matching so it
/// applies equally to ordinary loss and "can't have or gain" prohibitions.
///
/// CR 702.11e likewise makes losing hexproof remove every "hexproof from
/// [quality]" ability.
pub(crate) fn object_ability_matches_loss(candidate: &Ability, template: &Ability) -> bool {
    object_abilities_match(candidate, template)
        || matches!(
            (&candidate.kind, &template.kind),
            (AbilityKind::Static(candidate), AbilityKind::Static(template))
                if static_ability_family_matches_loss(candidate, template)
        )
}

/// Static-ability form of [`object_ability_matches_loss`].
pub(crate) fn static_ability_matches_loss(
    candidate: &crate::static_abilities::StaticAbility,
    template: &crate::static_abilities::StaticAbility,
) -> bool {
    candidate == template || static_ability_family_matches_loss(candidate, template)
}

/// Rule-defined families: losing banding removes "bands with other"
/// (CR 702.22h); losing hexproof removes "hexproof from" (CR 702.11e).
fn static_ability_family_matches_loss(
    candidate: &crate::static_abilities::StaticAbility,
    template: &crate::static_abilities::StaticAbility,
) -> bool {
    use crate::static_abilities::StaticAbilityId;
    matches!(
        (template.id(), candidate.id()),
        (StaticAbilityId::Banding, StaticAbilityId::BandsWithOther)
            | (StaticAbilityId::Hexproof, StaticAbilityId::HexproofFrom)
    )
}

/// Record and enforce characteristic-level ability prohibitions.
///
/// Unlike ordinary layer-6 removals, a "can't have or gain" prohibition wins
/// over grants regardless of timestamp. Keeping the templates on the in-flight
/// calculated characteristics also makes dependency simulations observe the
/// same result as the main layer calculators.
pub(crate) fn enforce_ability_gain_prohibitions(
    chars: &mut CalculatedCharacteristics,
    modification: &Modification,
) {
    if let Modification::RemoveAbilityGeneric { ability, mode } = modification
        && mode.prohibits_gain()
        && !chars
            .ability_gain_prohibitions()
            .iter()
            .any(|existing| object_ability_matches_loss(existing, ability))
    {
        chars.rare_mut().ability_gain_prohibitions.push(ability.clone());
    }

    prune_ability_gain_prohibitions(chars);
}

pub(crate) fn prune_ability_gain_prohibitions(chars: &mut CalculatedCharacteristics) {
    if chars.ability_gain_prohibitions().is_empty() {
        return;
    }

    let prohibited = chars.ability_gain_prohibitions().to_vec();
    chars.abilities.retain(|candidate| {
        !prohibited
            .iter()
            .any(|template| object_ability_matches_loss(candidate, template))
    });
    chars.static_abilities.retain(|candidate| {
        !prohibited.iter().any(|template| {
            matches!(
                &template.kind,
                AbilityKind::Static(prohibited_static)
                    if static_ability_matches_loss(candidate, prohibited_static)
            )
        })
    });
}

fn ability_copy_candidate_ids(
    objects: &ObjectMap,
    filter: &ObjectFilter,
    context: &crate::target::FilterContext,
) -> Vec<ObjectId> {
    objects
        .values()
        .filter(|candidate| filter.zone.is_none_or(|zone| candidate.zone == zone))
        .filter(|candidate| {
            filter.tagged_constraints.iter().all(|constraint| {
                if constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject {
                    return true;
                }
                // Identity does not depend on layers. Missing tags may have
                // intrinsic semantics, so leave those to the complete predicate.
                context
                    .tagged_objects
                    .get(&constraint.tag)
                    .is_none_or(|snapshots| {
                        snapshots.iter().any(|snapshot| {
                            snapshot.object_id == candidate.id
                                || snapshot.stable_id == candidate.stable_id
                        })
                    })
            })
        })
        .map(|candidate| candidate.id)
        .collect()
}

/// Apply a modification to calculated characteristics.
fn apply_modification_to_chars(
    effect: &ContinuousEffect,
    chars: &mut CalculatedCharacteristics,
    objects: &ObjectMap,
    abilities_removed: &mut bool,
    effect_controller: PlayerId,
    effect_source: ObjectId,
    object: &Object,
    effects: &[ContinuousEffect],
    battlefield: &[ObjectId],
    commanders: &HashSet<ObjectId>,
    game: &crate::game_state::GameState,
) {
    chars.abilities.begin_effect(effect);
    let mut numeric_range_error = chars.numeric_range_error();
    let mut numeric_choice_error = chars.numeric_choice_error();
    match &effect.modification {
        Modification::MergeComponent { component, on_top } => {
            apply_merge_component(chars, object, *component, *on_top, effect, game);
        }

        // Layer 1: Copy
        Modification::CopyOf {
            copiable_values,
            preserve_source_abilities,
            retain_original_name,
            retain_original_types,
            name_override,
            name_override_surface,
            add_supertypes,
            ..
        } => {
            let Some(copiable_values) = copy_values_in_layer_frame(effect, copiable_values, effects, game) else { return; };
            let retained_types = (*retain_original_types).then(|| (chars.card_types.clone(), chars.supertypes.clone(), chars.subtypes.clone()));
            let retained_name = if *retain_original_name { Some(chars.name.to_string()) } else { name_override.clone() };
            let retained_other_name = chars.copy_values.as_ref().and_then(|values| values.other_copy_face.as_ref()).map(|face| face.name.clone()).unwrap_or_else(|| chars.name.to_string());
            copy_characteristics_from_copiable_values(
                selected_copy_face(copiable_values.as_ref(), game.is_flipped(object.id) && !live_copy_frame_active(game)),
                chars,
                *preserve_source_abilities,
                &retained_name,
                name_override_surface,
                add_supertypes,
                Some(effect.into()),
            );
            if let Some((card_types, supertypes, subtypes)) = retained_types {
                chars.card_types = card_types; chars.supertypes = supertypes; chars.subtypes = subtypes;
                if let Some(values) = chars.copy_values.as_mut() {
                    let values = Arc::make_mut(values);
                    values.card_types = chars.card_types.to_vec();
                    values.supertypes = chars.supertypes.to_vec();
                    values.subtypes = chars.subtypes.to_vec();
                }
            }
            if *retain_original_name {
                if let Some(other) = chars.copy_values.as_mut().filter(|values| values.other_copy_face.is_some()).and_then(|values| Arc::make_mut(values).other_copy_face.as_mut()) { other.name = retained_other_name; }
            }
        }

        // Layer 2: Control
        Modification::ChangeController(new_controller) => {
            if game.control_acquisition_allowed(object.id, chars.controller, *new_controller) { chars.controller = *new_controller; }
        }
        Modification::ChangeControllerToEffectController => {
            if game.control_acquisition_allowed(object.id, chars.controller, effect.controller) { chars.controller = effect.controller; }
        }
        Modification::ChangeText { .. } => {
            // Legacy wire vocabulary. New instructions use RewriteText.
        }
        Modification::RewriteText(change) => text_changes::apply_text_change(chars, *change, object),
        Modification::RemoveOptionalTextFragments(mask) => optional_text_fragments::apply_removed_mask(chars,*mask,object),
        Modification::SetTextBox(overlay) => {
            chars.compiled_card_text = overlay.compiled_card_text.clone();
            chars.ability_labels = overlay.ability_labels.clone();
            replace_rules_text_abilities(
                chars,
                overlay.abilities.to_vec(),
                Some(effect.into()),
                false,
            );
            chars.static_abilities = extract_static_abilities(&chars.abilities).into();
        }
        Modification::SetName(name) => {
            chars.set_name_set_timestamp(Some(effect.timestamp));
            chars.name = name.clone().into();
            chars.set_alternate_name(None);
        }
        Modification::InsertNameWords {
            words,
            after_word_count,
        } => {
            chars.name = insert_name_sticker_words(&chars.name, words, *after_word_count).into();
        }

        // Layer 4: Type changes
        Modification::AddCardTypes(types) => {
            for t in types {
                if !chars.card_types.contains(t) {
                    chars.card_types.push(*t);
                }
            }
        }
        Modification::RemoveCardTypes(types) => {
            remove_card_types_and_prune_subtypes(&mut chars.card_types, &mut chars.subtypes, types);
        }
        Modification::SetCardTypes(types) => {
            replace_card_types_and_prune_subtypes(
                &mut chars.card_types,
                &mut chars.subtypes,
                types,
            );
        }
        Modification::SetCreatureTypesFrom { donor, retained } => {
            if let Some(donor) = calculate_characteristics_with_effects(
                *donor, objects, effects, battlefield, commanders, game,
            ) {
                set_creature_types_from(chars, &donor.subtypes, retained, game);
            }
        }
        Modification::AddSubtypes(subtypes) => {
            for subtype in subtypes {
                let subtype=game.admitted_subtype(*subtype);
                if card_types_support_subtype(&chars.card_types,subtype) {merge_characteristic_subtype(&mut chars.subtypes,subtype);}
            }
        }
        Modification::RemoveSubtypes(subtypes) => {chars.subtypes.retain(|st|!subtypes.contains(st));}
        Modification::SetSubtypes(subtypes) => {
            let subtypes:Vec<_>=subtypes.iter().map(|ty|game.admitted_subtype(*ty)).collect();
            replace_subtypes_for_set(&mut chars.subtypes,&subtypes);
            let card_types=chars.card_types.clone();
            chars.subtypes.retain(|st|!subtypes.contains(st)||card_types_support_subtype(&card_types,*st));
        }
        Modification::SetAuraAttachmentFilter(filter) => {
            replace_enchant_metadata(chars, filter);
        }
        Modification::AddSupertypes(supertypes) => {
            for st in supertypes {
                if !chars.supertypes.contains(st) {
                    chars.supertypes.push(*st);
                }
            }
        }

        // Layer 5: Color changes
        Modification::AddColors(colors) => {
            chars.colors = chars.colors.union(*colors);
        }
        Modification::RemoveColors(colors) => {
            // Remove colors using bitwise AND with NOT
            let current = chars.colors;
            chars.colors = ColorSet::new();
            for color in Color::ALL {
                if current.contains(color) && !colors.contains(color) {
                    chars.colors = chars.colors.with(color);
                }
            }
        }
        Modification::SetColors(colors) => {
            chars.colors = *colors;
        }

        // Layer 6: Ability changes
        Modification::AddAbility(ability) => {
            push_granted_static_ability(chars, ability.clone());
        }
        Modification::AddAbilityGeneric(ability) => {
            let bound_ability = bind_effect_controller_in_ability(ability, effect_controller);
            push_granted_complete_ability(chars, bound_ability);
        }
        Modification::SetAbilities(abilities) => {
            chars.abilities.replace_with_origin(abilities.clone(), Some(effect.into()));
            chars.static_abilities.clear();
            for ability in abilities {
                if let AbilityKind::Static(ref sa) = ability.kind {
                    chars.static_abilities.push(sa.clone());
                }
            }
        }
        Modification::CopyActivatedAbilities {
            excluded_ability_designations,
            filter,
            counter,
            include_mana,
            only_loyalty,
            exclude_source_name,
            exclude_source_id,
            force_once_each_turn,
            exclude_loyalty,
        } => {
            use crate::ability::AbilityKind;

            // Reuse the effect list this derivation was given instead of
            // regenerating every continuous effect in the game. Regenerating
            // re-enters static-effect generation, which re-enters characteristic
            // calculation, which lands back here — so a board with a
            // copy-activated-abilities source (Agatha's Soul Cauldron) paid a
            // full effect rebuild per candidate per layer pass.
            let commanders = game.commander_objects();
            let battlefield = &game.battlefield;

            // Zone is independent of layers. Reject impossible donors before
            // recursively deriving their abilities; otherwise an exile-only
            // grant recursively evaluates the entire battlefield for every
            // recipient and dependency probe.
            let donor_context = continuous_filter_context(game, effect_controller, effect_source);
            let mut candidate_ids = ability_copy_candidate_ids(objects, filter, &donor_context);
            candidate_ids.sort();

            for candidate_id in candidate_ids {
                let Some(candidate) = objects.get(&candidate_id) else {
                    continue;
                };
                if *exclude_source_id && candidate.id == object.id {
                    continue;
                }
                if let Some(counter_type) = counter
                    && candidate.counters.get(counter_type).copied().unwrap_or(0) == 0
                {
                    continue;
                }

                let Some(candidate_chars) = calculate_characteristics_with_effects_simple(
                    candidate.id,
                    objects,
                    &effects,
                    battlefield,
                    commanders,
                    game,
                ) else {
                    continue;
                };

                if !crate::continuous::characteristics_in_effect_range(game, effect, candidate.id, &candidate_chars)
                    || (*exclude_source_name && crate::filter::ObjectNames::layered(object, chars, game)
                        .shares(crate::filter::ObjectNames::layered(candidate, &candidate_chars, game), game))
                {
                    continue;
                }
                if !filter_matches_with_characteristics_in_context(
                    filter,
                    candidate,
                    &candidate_chars,
                    game,
                    &donor_context,
                ) {
                    continue;
                }

                for (ability_index, ability) in candidate_chars.abilities.iter().enumerate() {
                    if excluded_ability_designations.iter().any(|name| ability.has_designation(name)) { continue; }
                    let AbilityKind::Activated(activated) = &ability.kind else {
                        continue;
                    };
                    if *only_loyalty && !activated.is_loyalty_ability() {
                        continue;
                    }
                    if *exclude_loyalty && activated.is_loyalty_ability() {
                        continue;
                    }
                    if ability_is_mana_for_object(ability, game, candidate) && !*include_mana {
                        continue;
                    }
                    let mut copied = ability.clone();
                    if *force_once_each_turn
                        && let AbilityKind::Activated(activated) = &mut copied.kind
                    {
                        // CR 602.5b / 113.3: the once-each-turn limit is added to the
                        // borrowed ability's own restrictions, never replacing them.
                        crate::continuous::add_once_each_turn_activation_limit(activated);
                    }
                    chars.abilities.push_with_origin(
                        copied,
                        AbilityOrigin::Borrowed {
                            effect: effect.into(),
                            source: candidate.id,
                            origin: Box::new(
                                candidate_chars
                                    .abilities
                                    .origin(ability_index)
                                    .unwrap()
                                    .clone(),
                            ),
                        },
                    );
                }
            }
        }
        Modification::CopyStaticAbilityVariants {
            excluded_ability_designations,
            copy_all,
            filter,
            selectors,
            exclude_source_id,
        } => {
            copy_static_ability_variants_into(
                chars,
                filter,
                selectors,
                *copy_all,
                excluded_ability_designations,
                *exclude_source_id,
                object,
                objects,
                effects,
                battlefield,
                commanders,
                game,
                effect,
            );
        }
        Modification::CopyTriggeredAbilities {
            excluded_ability_designations,
            filter,
            exclude_source_name,
            exclude_source_id,
        } => {
            use crate::ability::AbilityKind;

            // Reuse the effect list this derivation was given instead of
            // regenerating every continuous effect in the game. Regenerating
            // re-enters static-effect generation, which re-enters characteristic
            // calculation, which lands back here — so a board with a
            // copy-activated-abilities source (Agatha's Soul Cauldron) paid a
            // full effect rebuild per candidate per layer pass.
            let commanders = game.commander_objects();
            let battlefield = &game.battlefield;

            // Zone is independent of layers. Reject impossible donors before
            // recursively deriving their abilities; otherwise an exile-only
            // grant recursively evaluates the entire battlefield for every
            // recipient and dependency probe.
            let donor_context = continuous_filter_context(game, effect_controller, effect_source);
            let mut candidate_ids = ability_copy_candidate_ids(objects, filter, &donor_context);
            candidate_ids.sort();

            for candidate_id in candidate_ids {
                let Some(candidate) = objects.get(&candidate_id) else {
                    continue;
                };
                if *exclude_source_id && candidate.id == object.id {
                    continue;
                }

                let Some(candidate_chars) = calculate_characteristics_with_effects_simple(
                    candidate.id,
                    objects,
                    &effects,
                    battlefield,
                    commanders,
                    game,
                ) else {
                    continue;
                };

                if !crate::continuous::characteristics_in_effect_range(game, effect, candidate.id, &candidate_chars)
                    || (*exclude_source_name && crate::filter::ObjectNames::layered(object, chars, game)
                        .shares(crate::filter::ObjectNames::layered(candidate, &candidate_chars, game), game))
                {
                    continue;
                }
                if !filter_matches_with_characteristics_in_context(
                    filter,
                    candidate,
                    &candidate_chars,
                    game,
                    &donor_context,
                ) {
                    continue;
                }

                for (slot, ability) in candidate_chars.abilities.iter().enumerate() {
                    if excluded_ability_designations.iter().any(|name| ability.has_designation(name)) { continue; }
                    if matches!(ability.kind, AbilityKind::Triggered(_)) {
                        chars.abilities.push_with_origin(ability.clone(), AbilityOrigin::Borrowed {
                            effect: effect.into(),
                            source: candidate.id,
                            origin: Box::new(candidate_chars.abilities.origin(slot)
                                .expect("copied trigger retains its donor origin").clone()),
                        });
                    }
                }
            }
        }
        Modification::AddCombatDamageDrawAbility => {
            chars.abilities.push(Ability::triggered(
                crate::triggers::Trigger::this_deals_combat_damage_to_player(
                    crate::target::PlayerFilter::Any,
                ),
                vec![crate::effect::Effect::draw(1)],
            ));
        }
        Modification::RemoveAbility(ability) => {
            // Compare abilities directly using new type
            chars.abilities.retain(|a| {
                if let AbilityKind::Static(ref sa) = a.kind {
                    !static_ability_matches_loss(sa, ability)
                } else {
                    true
                }
            });
            chars
                .static_abilities
                .retain(|sa| !static_ability_matches_loss(sa, ability));
        }
        Modification::RemoveAbilityGeneric { ability, .. } => {
            chars
                .abilities
                .retain(|candidate| !object_ability_matches_loss(candidate, ability));
            if let AbilityKind::Static(static_ability) = &ability.kind {
                chars
                    .static_abilities
                    .retain(|candidate| !static_ability_matches_loss(candidate, static_ability));
            }
        }
        Modification::RemoveStaticAbilityFamily(id) => {
            chars.abilities.retain(|candidate| {
                !matches!(&candidate.kind, AbilityKind::Static(ability) if ability.id() == *id)
            });
            chars
                .static_abilities
                .retain(|candidate| candidate.id() != *id);
        }
        Modification::RemoveAllAbilities | Modification::RemoveLandRulesTextAbilities => {
            remove_all_abilities_for_effect(effect, chars);
            *abilities_removed = true;
        }
        Modification::RemoveAllAbilitiesExceptMana => {
            chars.abilities.casting_ability_loss = Some(effect.timestamp);
            chars
                .abilities
                .retain(|ability| ability_is_mana_for_object(ability, game, object));
            chars.static_abilities.clear();
            *abilities_removed = true;
        }

        // Layer 7a: Characteristic-defining P/T
        Modification::SetPower { value, sublayer }
            if *sublayer == PtSublayer::CharacteristicDefining =>
        {
            chars.power = Some(layer_resolution::resolve_characteristic_value_direct_for_recipient(
                value,
                objects,
                effects,
                battlefield,
                commanders,
                effect_source,
                object.id,
                effect_controller,
                game,
                &mut numeric_range_error,
                &mut numeric_choice_error,
                effect.originating_ability.as_ref().map(|origin| &origin.ability),
            ));
        }
        Modification::SetToughness { value, sublayer }
            if *sublayer == PtSublayer::CharacteristicDefining =>
        {
            chars.toughness = Some(layer_resolution::resolve_characteristic_value_direct_for_recipient(
                value,
                objects,
                effects,
                battlefield,
                commanders,
                effect_source,
                object.id,
                effect_controller,
                game,
                &mut numeric_range_error,
                &mut numeric_choice_error,
                effect.originating_ability.as_ref().map(|origin| &origin.ability),
            ));
        }
        Modification::SetPowerToughness {
            power,
            toughness,
            sublayer,
        } if *sublayer == PtSublayer::CharacteristicDefining => {
            let p = layer_resolution::resolve_characteristic_value_direct_for_recipient(
                power,
                objects,
                effects,
                battlefield,
                commanders,
                effect_source,
                object.id,
                effect_controller,
                game,
                &mut numeric_range_error,
                &mut numeric_choice_error,
                effect.originating_ability.as_ref().map(|origin|&origin.ability),
            );
            chars.power = Some(p);
            chars.toughness = Some(if toughness == power {
                p
            } else {
                layer_resolution::resolve_characteristic_value_direct_for_recipient(
                    toughness,
                    objects,
                    effects,
                    battlefield,
                    commanders,
                    effect_source,
                    object.id,
                    effect_controller,
                    game,
                    &mut numeric_range_error,
                    &mut numeric_choice_error,
                    effect.originating_ability.as_ref().map(|origin|&origin.ability),
                )
            });
        }

        // Layer 7b: Setting P/T
        Modification::SetPower { value, sublayer } if *sublayer == PtSublayer::Setting => {
            chars.power = Some(layer_resolution::resolve_characteristic_value_direct_for_recipient(
                value,
                objects,
                effects,
                battlefield,
                commanders,
                effect_source,
                object.id,
                effect_controller,
                game,
                &mut numeric_range_error,
                &mut numeric_choice_error,
                effect.originating_ability.as_ref().map(|origin| &origin.ability),
            ));
        }
        Modification::SetToughness { value, sublayer } if *sublayer == PtSublayer::Setting => {
            chars.toughness = Some(layer_resolution::resolve_characteristic_value_direct_for_recipient(
                value,
                objects,
                effects,
                battlefield,
                commanders,
                effect_source,
                object.id,
                effect_controller,
                game,
                &mut numeric_range_error,
                &mut numeric_choice_error,
                effect.originating_ability.as_ref().map(|origin| &origin.ability),
            ));
        }
        Modification::SetPowerToughness {
            power,
            toughness,
            sublayer,
        } if *sublayer == PtSublayer::Setting => {
            chars.power = Some(layer_resolution::resolve_characteristic_value_direct_for_recipient(
                power,
                objects,
                effects,
                battlefield,
                commanders,
                effect_source,
                object.id,
                effect_controller,
                game,
                &mut numeric_range_error,
                &mut numeric_choice_error,
                effect.originating_ability.as_ref().map(|origin| &origin.ability),
            ));
            chars.toughness = Some(layer_resolution::resolve_characteristic_value_direct_for_recipient(
                toughness,
                objects,
                effects,
                battlefield,
                commanders,
                effect_source,
                object.id,
                effect_controller,
                game,
                &mut numeric_range_error,
                &mut numeric_choice_error,
                effect.originating_ability.as_ref().map(|origin| &origin.ability),
            ));
        }

        // Layer 7c: Modifying P/T
        Modification::ModifyPower(delta) => {
            add_pt_checked(
                &mut chars.power,
                i128::from(*delta),
                &mut numeric_range_error,
                "power",
            );
        }
        Modification::ModifyToughness(delta) => {
            add_pt_checked(
                &mut chars.toughness,
                i128::from(*delta),
                &mut numeric_range_error,
                "toughness",
            );
        }
        Modification::ModifyPowerToughness {
            power: p_delta,
            toughness: t_delta,
        } => {
            add_pt_checked(
                &mut chars.power,
                i128::from(*p_delta),
                &mut numeric_range_error,
                "power",
            );
            add_pt_checked(
                &mut chars.toughness,
                i128::from(*t_delta),
                &mut numeric_range_error,
                "toughness",
            );
        }
        Modification::ModifyPowerToughnessValue {
            power: power_value,
            toughness: toughness_value,
        } => {
            let p_delta = layer_resolution::resolve_characteristic_value_direct_for_recipient(
                power_value,
                objects,
                effects,
                battlefield,
                commanders,
                effect_source,
                object.id,
                effect_controller,
                game,
                &mut numeric_range_error,
                &mut numeric_choice_error,
                effect.originating_ability.as_ref().map(|origin| &origin.ability),
            );
            let t_delta = layer_resolution::resolve_characteristic_value_direct_for_recipient(
                toughness_value,
                objects,
                effects,
                battlefield,
                commanders,
                effect_source,
                object.id,
                effect_controller,
                game,
                &mut numeric_range_error,
                &mut numeric_choice_error,
                effect.originating_ability.as_ref().map(|origin| &origin.ability),
            );
            add_pt_checked(
                &mut chars.power,
                i128::from(p_delta),
                &mut numeric_range_error,
                "power",
            );
            add_pt_checked(
                &mut chars.toughness,
                i128::from(t_delta),
                &mut numeric_range_error,
                "toughness",
            );
        }
        Modification::ModifyPowerToughnessByCreatureTypes { power: dp, toughness: dt } => {
            let count = crate::continuous::creature_type_count(&chars.subtypes);
            add_pt_checked(&mut chars.power, dp.delta(count), &mut numeric_range_error, "power");
            add_pt_checked(&mut chars.toughness, dt.delta(count), &mut numeric_range_error, "toughness");
        }
        Modification::ModifyPowerToughnessByColorCount {
            power_multiplier,
            toughness_multiplier,
        } => {
            let color_count = chars.colors.count() as i32;
            add_pt_checked(
                &mut chars.power,
                i128::from(*power_multiplier).saturating_mul(i128::from(color_count)),
                &mut numeric_range_error,
                "power",
            );
            add_pt_checked(
                &mut chars.toughness,
                i128::from(*toughness_multiplier).saturating_mul(i128::from(color_count)),
                &mut numeric_range_error,
                "toughness",
            );
        }

        // Layer 7e: Switching P/T
        Modification::SwitchPowerToughness => {
            std::mem::swap(&mut chars.power, &mut chars.toughness);
        }

        // Catch any unhandled SetPower/SetToughness/SetPowerToughness with other sublayers
        Modification::SetPower { .. }
        | Modification::SetToughness { .. }
        | Modification::SetPowerToughness { .. } => {
            // These should have been handled by the sublayer-specific cases above
        }

        // Direct restriction modifications materialize as static abilities in
        // the ability layer, matching the single-object layer resolver.
        Modification::Restriction(restriction) => {
            push_granted_static_ability(chars, restriction.ability().clone());
        }

        // Other modifications that don't affect characteristics calculation
        Modification::RemoveSupertypes(supertypes) => {
            chars.supertypes.retain(|st| !supertypes.contains(st));
        }
        Modification::AddAllSubtypesOfFamily(family) => {
            merge_characteristic_subtypes_batch(&mut chars.subtypes, game.subtypes_in_family(*family));
        }
        Modification::RemoveAllSubtypesOfFamily(family) => {
            chars.subtypes.retain(|st| !st.belongs_to_family(*family));
        }
        Modification::RemoveAllCreatureTypes => {
            chars.subtypes.retain(|st| !st.is_creature_type());
        }
        Modification::MakeColorless => {
            chars.colors = ColorSet::new();
        }
    }
    if numeric_range_error.is_some() {
        chars.set_numeric_range_error(numeric_range_error);
    }
    if numeric_choice_error.is_some() {
        chars.set_numeric_choice_error(numeric_choice_error);
    }
    canonicalize_subtype_associations(&mut chars.subtypes,game);
    enforce_ability_gain_prohibitions(chars, &effect.modification);
    if effect
        .modification
        .pt_sublayer()
        .is_some_and(|layer| layer <= PtSublayer::Setting)
    {
        chars.record_base_pt();
    }
}

/// Blank underscore lines are not words (CR 123.6); punctuation inside a word is.
pub fn insert_name_sticker_words(name: &str, sticker: &str, after: usize) -> String {
    let mut words: Vec<&str> = name
        .split_whitespace()
        .filter(|word| !word.chars().all(|ch| ch == '_'))
        .collect();
    let position = after.min(words.len());
    words.splice(position..position, sticker.split_whitespace());
    words.join(" ")
}

/// Add "activate ... only once each turn" to an activated ability on top of
/// its existing timing and restrictions (CR 602.5b).
pub(crate) fn add_once_each_turn_activation_limit(
    activated: &mut crate::ability::ActivatedAbility,
) {
    if activated.timing == crate::ability::ActivationTiming::AnyTime {
        activated.timing = crate::ability::ActivationTiming::OncePerTurn;
        return;
    }
    if activated.timing == crate::ability::ActivationTiming::OncePerTurn {
        return;
    }
    let limit = crate::ConditionExpr::MaxActivationsPerTurn(1);
    if !activated.activation_restrictions.contains(&limit) {
        activated.activation_restrictions.push(limit);
    }
}

#[cfg(test)]
mod relative_control_value_tests {
    use super::*;

    #[test]
    fn continuous_control_recipient_preserves_literal_and_effect_relative_values() {
        let mut game = crate::game_state::GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = game.players[0].id;
        let bob = game.players[1].id;
        let card =
            crate::card::CardBuilder::new(crate::ids::CardId::new(), "Control value recipient")
                .card_types(vec![crate::types::CardType::Artifact])
                .build();
        let target = game.create_object_from_card(&card, alice, crate::zone::Zone::Battlefield);
        for (modification, expected) in [
            (Modification::ChangeController(alice), alice),
            (Modification::ChangeControllerToEffectController, bob),
        ] {
            let effect =
                ContinuousEffect::new(target, bob, EffectTarget::Specific(target), modification);
            assert_eq!(effect.modification.layer(), Layer::Control);
            let object = game.object(target).unwrap();
            let mut simulated = initial_characteristics(object, game.turn.turn_number, Some(&game));
            crate::dependency::apply_continuous_effect_to_chars_for_dependency(
                &effect,
                &mut simulated,
                object,
                &game,
            );
            assert_eq!(simulated.controller, expected);
            let calculated = calculate_characteristics_with_effects(
                target,
                game.objects_map(),
                &[effect],
                &game.battlefield,
                game.commander_objects(),
                &game,
            )
            .expect("control value fixture has complete characteristics");
            assert_eq!(calculated.controller, expected);
            assert_eq!(game.object(target).unwrap().owner, alice);
            assert_eq!(game.current_controller(target), Some(alice));
        }
    }
}

impl Modification {
    pub fn visit_owned_effects(&self, visitor: &mut dyn FnMut(&crate::effect::Effect)) {
        let visitor = std::cell::RefCell::new(visitor);
        let result = self.clone().try_map_payloads(
            |value| {
                crate::ability::visit_static_owned_effects(&value, &mut **visitor.borrow_mut());
                Ok::<_, std::convert::Infallible>(value)
            },
            |value| {
                crate::ability::visit_owned_effects(&value, &mut **visitor.borrow_mut());
                Ok(value)
            },
            |value| {
                for ability in value.abilities.iter() {
                    crate::ability::visit_owned_effects(ability, &mut **visitor.borrow_mut());
                }
                Ok(value)
            },
            |value| {
                for ability in value.abilities.iter() {
                    crate::ability::visit_owned_effects(ability, &mut **visitor.borrow_mut());
                }
                Ok(value)
            },
            |value| {
                crate::continuous::RetainedRestriction::from(value.clone())
                    .try_map_ability(|ability| {
                        crate::ability::visit_static_owned_effects(
                            &ability,
                            &mut **visitor.borrow_mut(),
                        );
                        Ok(ability)
                    })
                    .map(|_| value)
            },
            |value| {
                crate::object::RetainedAuraAttachmentMetadata::from(value.clone())
                    .try_map_ability(|ability| {
                        crate::ability::visit_static_owned_effects(
                            &ability,
                            &mut **visitor.borrow_mut(),
                        );
                        Ok(ability)
                    })
                    .map(|_| value)
            },
        );
        match result {
            Ok(_) => {}
            Err(never) => match never {},
        }
    }
}

#[cfg(test)]
#[path = "continuous/intrinsic_land_mana_tests.rs"]
mod intrinsic_land_mana_tests;

/// Creature spells all players have cast this game (CR 601.2i completed
/// casts), for "until a player casts a creature spell".
pub(crate) fn creature_spells_cast_this_game(game: &crate::game_state::GameState) -> u32 {
    game.players
        .iter()
        .map(|player| player.creature_spells_cast_this_game)
        .fold(0u32, u32::saturating_add)
}

#[cfg(test)]
#[path="continuous/merged_casting_ability_tests.rs"]
mod merged_casting_ability_tests;
