//! Modular trigger system for MTG.
//!
//! This module provides a trait-based architecture for trigger matching.
//! Each trigger type implements the `TriggerMatcher` trait, allowing for:
//! - Co-located tests with each trigger implementation
//! - Self-contained matching logic
//! - Easy addition of new triggers without modifying central dispatcher
//!
//! # Module Structure
//!
//! ```text
//! triggers/
//!   mod.rs              - This file, module organization and Trigger wrapper
//!   matcher_trait.rs    - TriggerMatcher trait and TriggerContext
//!   event.rs            - GameEvent enum and related types
//!   zone_changes/       - ETB, dies, LTB triggers
//!   phase_step/         - Upkeep, draw step, end step triggers
//!   combat/             - Attack, block, damage triggers
//!   life_damage/        - Life gain/loss, damage triggers
//!   spell_ability/      - Spell cast, ability activation triggers
//!   cards/              - Draw, discard triggers
//!   counters/           - Counter placement triggers
//!   other/              - Tap, untap, sacrifice triggers
//!   special/            - Undying, persist, custom triggers
//! ```
//!
//! # Usage
//!
//! Triggers can be created using factory methods on the `Trigger` struct:
//!
//! ```ignore
//! use ironsmith::triggers::Trigger;
//!
//! // Create a "dies" trigger for any creature
//! let trigger = Trigger::dies(ObjectFilter::creature());
//!
//! // Create a "this enters the battlefield" trigger
//! let trigger = Trigger::this_enters_battlefield();
//!
//! // Check if a trigger matches an event
//! let matches = trigger.matches(&event, &ctx);
//! ```
use crate::events::KeywordActionKind;

pub mod check;
pub mod clause_reading;
pub(crate) mod class_event_choice;
pub(crate) mod acquisition;
pub mod event;
pub mod matcher_trait;
mod model_interpreter;

// Trigger category submodules
pub mod cards;
pub mod combat;
pub mod counters;
pub mod life_damage;
pub mod other;
pub mod phase_step;
pub mod special;
pub mod spell_ability;
pub mod tokens;
pub mod zone_changes;

// Re-export core types
pub(crate) use check::{check_triggers_batch, compute_trigger_matching_identity};
pub use check::{
    ActiveStateTriggerKey, DelayedTrigger, PendingDelayedTriggerPayment, TriggerIdentity,
    TriggerQueue, TriggeredAbilityEntry, TriggeredAbilitySourceKind, check_delayed_triggers,
    check_delayed_triggers_for_simultaneous_events, check_state_triggers, check_triggers,
    check_triggers_checked,
    compute_delayed_trigger_identity, compute_trigger_identity, generate_step_trigger_events,
    generate_step_trigger_events_for_active_players, player_filter_matches_with_context,
    verify_intervening_if,
};
pub use check::{verify_intervening_if_checked, verify_intervening_if_at_resolution_checked};
pub use event::{AttackEventTarget, DamageEventTarget};
pub use matcher_trait::{TriggerContext, TriggerMatcher};
pub use clause_reading::{
    TriggerClauseReading, TriggerEventKind, TriggerLead, TriggerNounPhrase, TriggerQualifier,
    TriggerQualifierKind,
};
pub use model_interpreter::TriggerModelConversionError;
pub type TriggerEvent = crate::events::RawEvent;

// Re-export trigger implementations from submodules
pub use cards::*;
pub use combat::*;
pub use counters::*;
pub use life_damage::*;
pub use other::*;
pub use phase_step::*;
pub use special::*;
pub use spell_ability::*;
pub use tokens::*;
pub use zone_changes::*;

use crate::events::EventKind;
use crate::events::cause::CauseFilter;
use crate::ids::PlayerId;
use crate::object::CounterType;
use crate::tag::TagKey;
use crate::target::{ChooseSpec, ObjectFilter, PlayerFilter};
use crate::zone::Zone;
use std::sync::Arc;

/// Fold the tagged objects of a match that joins an already queued grouped
/// instance (one "one or more" event) into that instance: its group tags
/// ("them", "those creatures") name every object of the event.
pub(crate) fn merge_trigger_group_tags(
    into: &mut std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    from: &std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
) {
    let mut tags = from.keys().collect::<Vec<_>>();
    tags.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for tag in tags {
        let combined = into.entry(tag.clone()).or_default();
        for snapshot in &from[tag] {
            if !combined
                .iter()
                .any(|old| old.object_id == snapshot.object_id)
            {
                combined.push(snapshot.clone());
            }
        }
    }
}

/// Add the damaged player of `event` to a coalesced damage-batch trigger's
/// player set (`DAMAGE_BATCH_PLAYERS_TAG`), which the resolving ability reads
/// as "those opponents" / "each opponent dealt damage".
pub(crate) fn record_damage_batch_player(
    entry: &mut TriggeredAbilityEntry,
    event: &crate::triggers::TriggerEvent,
) {
    let Some(damage) = event.downcast::<crate::events::DamageEvent>() else {
        return;
    };
    let crate::events::DamageTarget::Player(player) = damage.target else {
        return;
    };
    let tag = crate::tag::TagKey::from(ironsmith_core::tag::DAMAGE_BATCH_PLAYERS_TAG);
    if entry
        .triggering_event
        .player_tags()
        .get(&tag)
        .is_some_and(|players| players.contains(&player))
    {
        return;
    }
    let mut tags = entry.triggering_event.player_tags().clone();
    tags.entry(tag).or_default().push(player);
    entry.triggering_event = entry.triggering_event.clone().with_player_tags(tags);
}

pub(crate) fn describe_player_filter_subject(filter: &PlayerFilter) -> String {
    match filter {
        PlayerFilter::You => "you".to_string(),
        PlayerFilter::NotYou => "a player other than you".to_string(),
        PlayerFilter::Opponent => "an opponent".to_string(),
        PlayerFilter::Any => "a player".to_string(),
        PlayerFilter::Teammate => "a teammate".to_string(),
        PlayerFilter::PlayerToYourLeft => "the player to your left".to_string(),
        PlayerFilter::OpponentToYourLeft => "the opponent to your left".to_string(),
        PlayerFilter::Monarch => "the monarch".to_string(),
        PlayerFilter::PlayerToYourRight => "the player to your right".to_string(),
        PlayerFilter::Active => "the active player".to_string(),
        PlayerFilter::Defending => "defending player".to_string(),
        PlayerFilter::Attacking => "the attacking player".to_string(),
        PlayerFilter::DamagedPlayer
        | PlayerFilter::EffectController
        | PlayerFilter::Specific(_)
        | PlayerFilter::MostLifeTied
        | PlayerFilter::LowestLifeTied
        | PlayerFilter::MostCardsInHand
        | PlayerFilter::CardsInHandAtLeastMoreThanYou { .. }
        | PlayerFilter::HasMoreLifeThanYou { .. }
        | PlayerFilter::OpponentWithMoreControlledObjectsThan { .. }
        | PlayerFilter::ControlsMost { .. }
        | PlayerFilter::ControlsFewestTied { .. } | PlayerFilter::OwnsMatchingObject { .. } | PlayerFilter::ControlsMatchingObject { .. } | PlayerFilter::WithMatchingAttachments { .. } | PlayerFilter::MostLifeTiedAmong { .. } | PlayerFilter::QuantityGreaterThanPlayer { .. }
        | PlayerFilter::OpponentOf(_)
        | PlayerFilter::PlayerToLeftOf(_)
        | PlayerFilter::MaxSpeed { .. }
        | PlayerFilter::CastCardTypeThisTurn(_)
        | PlayerFilter::TurnHistory(_)
        | PlayerFilter::AttackedBySourceThisTurn
        | PlayerFilter::WasDealtDamageBySourceThisGame { .. }
        | PlayerFilter::WasDealtCombatDamageBySourcesThisGame { .. }
        | PlayerFilter::LostLifeThisTurn { .. }
        | PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn { .. }
        | PlayerFilter::IteratedPlayer
        | PlayerFilter::Target(_)
        | PlayerFilter::AliasedTarget(_)
        | PlayerFilter::Excluding { .. } => "that player".to_string(),
        PlayerFilter::ChosenPlayer => "the chosen player".to_string(),
        PlayerFilter::TaggedPlayer(tag) if tag.as_str() == "enchanted" => {
            ironsmith_core::filter_model::enchanted_player_name()
        }
        PlayerFilter::TaggedPlayer(_) => "that player".to_string(),
        PlayerFilter::TargetPlayerOrControllerOfTarget => {
            "that player or that object's controller".to_string()
        }
        PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(relation) => {
            format!("that player or that object's {}", relation.noun())
        }
        PlayerFilter::ControllerOf(_) => "that object's controller".to_string(),
        PlayerFilter::OwnerOf(_) => "that object's owner".to_string(),
        PlayerFilter::AliasedOwnerOf(_) | PlayerFilter::AliasedControllerOf(_) => {
            "that player".to_string()
        }
    }
}

pub fn describe_player_filter_possessive(filter: &PlayerFilter) -> String {
    match filter {
        PlayerFilter::You => "your".to_string(),
        PlayerFilter::NotYou => "another player's".to_string(),
        PlayerFilter::Opponent => "each opponent's".to_string(),
        PlayerFilter::Any => "each player's".to_string(),
        PlayerFilter::Teammate => "a teammate's".to_string(),
        PlayerFilter::PlayerToYourLeft => "the player to your left's".to_string(),
        PlayerFilter::OpponentToYourLeft => "the opponent to your left's".to_string(),
        PlayerFilter::Monarch => "the monarch's".to_string(),
        PlayerFilter::PlayerToYourRight => "the player to your right's".to_string(),
        PlayerFilter::Active => "the active player's".to_string(),
        PlayerFilter::Defending => "defending player's".to_string(),
        PlayerFilter::Attacking => "the attacking player's".to_string(),
        PlayerFilter::DamagedPlayer
        | PlayerFilter::EffectController
        | PlayerFilter::Specific(_)
        | PlayerFilter::MostLifeTied
        | PlayerFilter::LowestLifeTied
        | PlayerFilter::MostCardsInHand
        | PlayerFilter::CardsInHandAtLeastMoreThanYou { .. }
        | PlayerFilter::HasMoreLifeThanYou { .. }
        | PlayerFilter::OpponentWithMoreControlledObjectsThan { .. }
        | PlayerFilter::ControlsMost { .. }
        | PlayerFilter::ControlsFewestTied { .. } | PlayerFilter::OwnsMatchingObject { .. } | PlayerFilter::ControlsMatchingObject { .. } | PlayerFilter::WithMatchingAttachments { .. } | PlayerFilter::MostLifeTiedAmong { .. } | PlayerFilter::QuantityGreaterThanPlayer { .. }
        | PlayerFilter::OpponentOf(_)
        | PlayerFilter::PlayerToLeftOf(_)
        | PlayerFilter::MaxSpeed { .. }
        | PlayerFilter::CastCardTypeThisTurn(_)
        | PlayerFilter::TurnHistory(_)
        | PlayerFilter::AttackedBySourceThisTurn
        | PlayerFilter::WasDealtDamageBySourceThisGame { .. }
        | PlayerFilter::WasDealtCombatDamageBySourcesThisGame { .. }
        | PlayerFilter::LostLifeThisTurn { .. }
        | PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn { .. }
        | PlayerFilter::ChosenPlayer
        | PlayerFilter::IteratedPlayer
        | PlayerFilter::Target(_)
        | PlayerFilter::AliasedTarget(_)
        | PlayerFilter::Excluding { .. } => "that player's".to_string(),
        PlayerFilter::TaggedPlayer(tag) if tag.as_str() == "enchanted" => {
            format!("{}'s", ironsmith_core::filter_model::enchanted_player_name())
        }
        PlayerFilter::TaggedPlayer(_) => "that player's".to_string(),
        PlayerFilter::TargetPlayerOrControllerOfTarget => {
            "that player's or that object's controller's".to_string()
        }
        PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(relation) => {
            format!("that player's or that object's {}'s", relation.noun())
        }
        PlayerFilter::ControllerOf(_) => "that object's controller's".to_string(),
        PlayerFilter::OwnerOf(_) => "that object's owner's".to_string(),
        PlayerFilter::AliasedOwnerOf(_) | PlayerFilter::AliasedControllerOf(_) => {
            "that player's".to_string()
        }
    }
}

/// Wrapper around a boxed TriggerMatcher for ergonomic usage.
///
/// This struct provides factory methods for creating common trigger types
/// and implements the TriggerMatcher trait by delegating to the inner matcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

pub struct Trigger {
    matcher: Arc<dyn TriggerMatcher>,
    intro_surface: Option<TriggerIntroSurface>,
    retained_model: Option<Arc<ironsmith_core::trigger_model::Trigger>>,
    acquisition: Option<acquisition::TriggerAcquisition>,
    pub(crate) legacy_text_identity: Option<TriggerIdentity>,
    text_change_cache: Arc<std::sync::Mutex<std::collections::HashMap<
        (ironsmith_core::TextChange, Option<TriggerIntroSurface>, Option<acquisition::TriggerAcquisition>),
        Result<Trigger, crate::continuous::text_changes::TextChangeDomainError>>>>,
}

impl std::fmt::Debug for Trigger {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Trigger")
            .field("matcher", &self.matcher)
            .field("intro_surface", &self.intro_surface)
            .finish()
    }
}

impl Clone for Trigger {
    fn clone(&self) -> Self {
        Self {
            matcher: Arc::clone(&self.matcher),
            intro_surface: self.intro_surface,
            retained_model: self.retained_model.clone(),
            acquisition: self.acquisition.clone(),
            legacy_text_identity: self.legacy_text_identity,
            text_change_cache: Arc::clone(&self.text_change_cache),
        }
    }
}

/// Custom trigger IDs are authored keys. Their explanatory labels can change
/// independently of the rule. Other modeled kinds carry typed qualifiers.
#[derive(Hash, PartialEq)]
enum MatcherKey<'a> {
    Custom(&'a str),
    State(Option<&'a crate::target::ObjectFilter>),
    Model(&'a ironsmith_core::trigger_model::TriggerKind),
}

fn matcher_key<'a>(
    matcher: &'a dyn TriggerMatcher,
    model: Option<&'a ironsmith_core::trigger_model::Trigger>,
) -> Option<MatcherKey<'a>> {
    use ironsmith_core::trigger_model::TriggerKind;
    match model.map(|model| &model.kind) {
        Some(TriggerKind::Custom { id, .. }) => Some(MatcherKey::Custom(id)),
        Some(TriggerKind::StateBasedObjects { filter, .. }) => Some(MatcherKey::State(Some(filter))),
        Some(TriggerKind::StateBased { .. }) => Some(MatcherKey::State(None)),
        Some(kind) => Some(MatcherKey::Model(kind)),
        None => {
            let any = matcher as &dyn std::any::Any;
            if let Some(trigger) = any.downcast_ref::<CustomTrigger>() {
                return Some(MatcherKey::Custom(trigger.id));
            }
            any.downcast_ref::<StateTrigger>().map(|trigger| MatcherKey::State(trigger.objects.as_ref()))
        }
    }
}

impl PartialEq for Trigger {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.matcher, &other.matcher)
            || matches!((matcher_key(self.matcher.as_ref(), self.compiled_model()),
                         matcher_key(other.matcher.as_ref(), other.compiled_model())),
                (Some(left), Some(right)) if left == right)
    }
}

impl Trigger {
    pub fn characteristic_gained(trigger: ironsmith_core::trigger_model::CharacteristicGainTrigger) -> Self {
        Self::new(trigger)
    }
    pub fn player_becomes_monarch(player: PlayerFilter) -> Self {
        Self::new(other::PlayerBecomesMonarchTrigger { player })
    }

    /// Process-local identity for immutable runtime cache eligibility. This is
    /// never a checkpoint reference or a substitute for a retained wire model.
    pub(crate) fn runtime_matcher_identity(&self) -> usize {
        Arc::as_ptr(&self.matcher) as *const () as usize
    }

    /// Create a new Trigger wrapping a TriggerMatcher implementation.
    pub fn new<T: TriggerMatcher + 'static>(matcher: T) -> Self {
        let retained_model = matcher.canonical_model().map(Arc::new);
        let intro_surface = retained_model
            .as_ref()
            .and_then(|model| model.intro_surface.as_ref())
            .map(|intro| match intro {
                ironsmith_core::trigger_model::TriggerIntroSurface::When => {
                    TriggerIntroSurface::When
                }
                ironsmith_core::trigger_model::TriggerIntroSurface::Whenever => {
                    TriggerIntroSurface::Whenever
                }
                ironsmith_core::trigger_model::TriggerIntroSurface::At => TriggerIntroSurface::At,
            });
        Self {
            matcher: Arc::new(matcher),
            intro_surface,
            retained_model,
            acquisition: None,
            legacy_text_identity: None,
            text_change_cache: Default::default(),
        }
    }

    /// Rewrite an immutable trigger definition once per directed change and
    /// preserve the matcher captured by earlier stack entries. Presentation
    /// is a cache dimension only, never an executable predicate.
    pub fn with_text_change(&self, change: ironsmith_core::TextChange)
        -> Result<Self, crate::continuous::text_changes::TextChangeDomainError>
    {
        let key = (change, self.intro_surface, self.acquisition.clone());
        if let Some(value) = self.text_change_cache.lock().unwrap_or_else(|poison| poison.into_inner())
            .get(&key).cloned() { return value; }
        let value = crate::continuous::text_change_triggers::rewrite_trigger_words(self, change)
            .map(|mut rewritten| {
                rewritten.acquisition = self.acquisition.clone();
                rewritten
            }).or_else(|error| {
                if crate::continuous::text_changes::structural_image_may_hold_source_word(
                    &self.compiled_model().map_or_else(|| format!("{:?}", self.matcher), |model| format!("{:?}", model.kind)), change) { Err(error) } else { Ok(self.clone()) }
            });
        if value.as_ref().is_ok_and(|rewritten| Arc::ptr_eq(&self.matcher, &rewritten.matcher)) {
            // Caching the original clone would create an Arc ownership cycle.
            return value;
        }
        let mut cache = self.text_change_cache.lock().unwrap_or_else(|poison| poison.into_inner());
        cache.entry(key).or_insert_with(|| value.clone()).clone()
    }

    pub fn with_intro_surface(mut self, intro: TriggerIntroSurface) -> Self {
        self.intro_surface = Some(intro);
        if let Some(model) = &mut self.retained_model {
            Arc::make_mut(model).intro_surface = Some(match intro {
                TriggerIntroSurface::When => {
                    ironsmith_core::trigger_model::TriggerIntroSurface::When
                }
                TriggerIntroSurface::Whenever => {
                    ironsmith_core::trigger_model::TriggerIntroSurface::Whenever
                }
                TriggerIntroSurface::At => ironsmith_core::trigger_model::TriggerIntroSurface::At,
            });
        }
        self
    }

    /// A definition-only quoted ability may be transformed before it is
    /// granted. Active rules text additionally needs this acquisition proof.
    pub(crate) fn acquired_identity(
        &self,
        definition: Option<ironsmith_core::LinkedExileDefinition>,
    ) -> Option<TriggerIdentity> {
        self.acquisition.as_ref()
            .filter(|acquisition| Some(acquisition.definition) == definition)
            .map(acquisition::TriggerAcquisition::identity)
    }

    /// The complete shared trigger vocabulary captured during model lowering.
    /// Presentation intro metadata remains separately available to the codec.
    pub(crate) fn hash_matcher(&self, state: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        if let Some(key) = matcher_key(self.matcher.as_ref(), self.compiled_model()) {
            key.hash(state);
        } else {
            self.matcher.as_ref().type_id().hash(state);
        }
    }

    pub fn compiled_model(&self) -> Option<&ironsmith_core::trigger_model::Trigger> {
        self.retained_model.as_deref()
    }

    pub fn intro_surface(&self) -> Option<TriggerIntroSurface> {
        self.intro_surface
    }

    /// Check if this trigger matches a game event.
    pub fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        self.matcher.matches(event, ctx)
    }

    pub(crate) fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        self.matcher.subscribed_kinds()
    }

    pub(crate) fn source_must_match_event_object(&self, event_kind: EventKind) -> bool {
        self.matcher.source_must_match_event_object(event_kind)
    }

    pub(crate) fn simultaneous_trigger_key(
        &self,
        event: &TriggerEvent,
    ) -> Option<matcher_trait::SimultaneousTriggerKey> {
        self.matcher.simultaneous_trigger_key(event)
    }

    /// Get the display text for this trigger.
    pub fn display(&self) -> String {
        let display = self.matcher.display();
        let Some(intro) = self.intro_surface else {
            return display;
        };
        ["Whenever ", "When ", "At "]
            .into_iter()
            .find_map(|prefix| display.strip_prefix(prefix))
            .map(|rest| format!("{} {rest}", intro.as_str()))
            .unwrap_or(display)
    }

    /// The word [`Self::display`] opens with: an authored intro word when
    /// one replaces the matcher's own (see [`TriggerMatcher::display_lead`]).
    pub fn display_lead(&self) -> Option<TriggerLead> {
        let lead = self.matcher.display_lead()?;
        Some(match self.intro_surface {
            Some(TriggerIntroSurface::When) => TriggerLead::When,
            Some(TriggerIntroSurface::Whenever) => TriggerLead::Whenever,
            Some(TriggerIntroSurface::At) => TriggerLead::At,
            None => lead,
        })
    }

    /// See [`TriggerMatcher::event_kind`].
    pub fn event_kind(&self) -> Option<TriggerEventKind> {
        self.matcher.event_kind()
    }

    /// See [`TriggerMatcher::display_names_this_turn`].
    pub fn display_names_this_turn(&self) -> bool {
        self.matcher.display_names_this_turn()
    }

    /// [`Self::display`] as typed parts (see
    /// [`TriggerMatcher::clause_reading`]); an authored intro word is the
    /// reading's lead.
    pub fn clause_reading(&self) -> Option<TriggerClauseReading> {
        let mut reading = self.matcher.clause_reading()?;
        if let Some(intro) = self.intro_surface {
            reading.lead = match intro {
                TriggerIntroSurface::When => TriggerLead::When,
                TriggerIntroSurface::Whenever => TriggerLead::Whenever,
                TriggerIntroSurface::At => TriggerLead::At,
            };
        }
        Some(reading)
    }

    pub fn downcast_ref<T: TriggerMatcher + 'static>(&self) -> Option<&T> {
        (self.matcher.as_ref() as &dyn std::any::Any).downcast_ref::<T>()
    }

    pub fn downcast_mut<T: TriggerMatcher + 'static>(&mut self) -> Option<&mut T> {
        let matcher = Arc::get_mut(&mut self.matcher)
            .and_then(|matcher| (matcher as &mut dyn std::any::Any).downcast_mut::<T>())?;
        // Only successful mutable access invalidates the model. Failed type or
        // shared-ownership checks cannot discard otherwise valid transport data.
        self.retained_model = None;
        self.acquisition = None;
        self.text_change_cache = Default::default();
        Some(matcher)
    }

    /// Whether this trigger uses snapshot-based matching.
    pub fn uses_snapshot(&self) -> bool {
        self.matcher.uses_snapshot()
    }

    /// Whether this trigger's source must be discovered from pre-event LKI.
    pub fn looks_back_for_source(&self, event: &TriggerEvent) -> bool {
        self.matcher.looks_back_for_source(event)
    }

    pub fn trigger_count(&self, event: &TriggerEvent) -> u32 {
        self.matcher.trigger_count(event)
    }

    pub fn trigger_count_with_context(&self, event: &TriggerEvent, ctx: &TriggerContext) -> u32 {
        self.matcher.trigger_count_with_context(event, ctx)
    }

    pub fn event_value_amount(&self, event: &TriggerEvent, ctx: &TriggerContext) -> Option<i32> {
        self.matcher.event_value_amount(event, ctx)
    }

    /// Saga chapter numbers for saga chapter triggers.
    pub fn saga_chapters(&self) -> Option<&[u32]> {
        self.matcher.saga_chapters()
    }

    /// Room data for a dungeon room ability's trigger (CR 309.4c).
    pub fn as_dungeon_room(&self) -> Option<&DungeonRoomTrigger> {
        self.matcher.dungeon_room()
    }

    // === Zone Change Triggers ===

    /// Create a "when this permanent enters the battlefield" trigger.
    pub fn this_enters_battlefield() -> Self {
        Self::new(ZoneChangeTrigger::this_enters_battlefield())
    }

    /// Create a "when [filter] enters the battlefield" trigger.
    pub fn enters_battlefield(filter: ObjectFilter, cause_filter: Option<CauseFilter>) -> Self {
        Self::new(ZoneChangeTrigger::enters_battlefield(filter).cause_filter(cause_filter))
    }

    /// Create a "when one or more [filter] enter the battlefield" trigger.
    pub fn enters_battlefield_one_or_more(
        filter: ObjectFilter,
        cause_filter: Option<CauseFilter>,
    ) -> Self {
        Self::new(
            ZoneChangeTrigger::enters_battlefield(filter)
                .cause_filter(cause_filter)
                .count(CountMode::OneOrMore),
        )
    }

    /// Create a "when [filter] enters the battlefield tapped" trigger.
    pub fn enters_battlefield_tapped(
        filter: ObjectFilter,
        _cause_filter: Option<CauseFilter>,
    ) -> Self {
        Self::new(EntersBattlefieldTappedTrigger::new(filter))
    }

    /// Create a "when [filter] enters the battlefield untapped" trigger.
    pub fn enters_battlefield_untapped(
        filter: ObjectFilter,
        _cause_filter: Option<CauseFilter>,
    ) -> Self {
        Self::new(EntersBattlefieldUntappedTrigger::new(filter))
    }

    /// Create a "when this creature dies" trigger.
    pub fn this_dies() -> Self {
        Self::new(ZoneChangeTrigger::this_dies())
    }

    /// Create a "when this permanent dies or is exiled" trigger.
    pub fn this_dies_or_is_exiled() -> Self {
        let dies = Trigger::new(ZoneChangeTrigger::this_dies());
        let exiled = Trigger::new(
            ZoneChangeTrigger::new()
                .from(Zone::Battlefield)
                .to(Zone::Exile)
                .this(),
        );
        Self::new(OrTrigger::new(vec![dies, exiled]))
    }

    /// Create a source-bound dies-or-exile trigger while preserving the
    /// source noun or name authored in Oracle text.
    pub fn this_dies_or_is_exiled_with_surface(
        surface: crate::target::SourceReferenceSurface,
    ) -> Self {
        let dies = Trigger::new(ZoneChangeTrigger::this_dies().this_surface(surface.clone()));
        let exiled = Trigger::new(
            ZoneChangeTrigger::new()
                .from(Zone::Battlefield)
                .to(Zone::Exile)
                .this()
                .this_surface(surface),
        );
        Self::new(OrTrigger::new(vec![dies, exiled]))
    }

    /// Create a "when [filter] dies" trigger.
    pub fn dies(filter: ObjectFilter) -> Self {
        Self::new(ZoneChangeTrigger::dies(filter))
    }

    /// Create a "whenever a creature dealt damage by this creature this turn dies" trigger.
    pub fn creature_dealt_damage_by_this_creature_this_turn_dies(victim: ObjectFilter) -> Self {
        Self::new(DiesDamagedByThisTurnTrigger::by_this_creature(victim))
    }

    /// Create a "whenever a creature dealt damage by equipped creature this turn dies" trigger.
    pub fn creature_dealt_damage_by_equipped_creature_this_turn_dies(victim: ObjectFilter) -> Self {
        Self::new(DiesDamagedByThisTurnTrigger::by_equipped_creature(victim))
    }

    /// Create a "whenever a creature dealt damage by enchanted creature this turn dies" trigger.
    pub fn creature_dealt_damage_by_enchanted_creature_this_turn_dies(
        victim: ObjectFilter,
    ) -> Self {
        Self::new(DiesDamagedByThisTurnTrigger::by_enchanted_creature(victim))
    }

    /// Create a death trigger qualified by damage this turn from any source
    /// matching the typed filter at the time that damage was dealt.
    pub fn creature_dealt_damage_by_filtered_source_this_turn_dies(
        victim: ObjectFilter,
        damager_filter: ObjectFilter,
    ) -> Self {
        Self::new(DiesDamagedByFilteredSourceThisTurnTrigger::new(
            victim,
            damager_filter,
        ))
    }

    /// Create a "when this permanent leaves the battlefield" trigger.
    pub fn this_leaves_battlefield() -> Self {
        Self::new(ZoneChangeTrigger::this_leaves_battlefield())
    }

    /// Create a "when you lose control of this [source]" trigger.
    pub fn source_controller_loses_control(source_description: impl Into<String>) -> Self {
        Self::new(SourceControllerLosesControlTrigger::new(source_description))
    }

    /// Create a "when [filter] leaves the battlefield" trigger.
    pub fn leaves_battlefield(filter: ObjectFilter) -> Self {
        Self::new(ZoneChangeTrigger::leaves_battlefield(filter))
    }

    /// Create a "when [filter] is put into a graveyard from anywhere" trigger.
    pub fn put_into_graveyard(filter: ObjectFilter) -> Self {
        Self::new(ZoneChangeTrigger::new().to(Zone::Graveyard).filter(filter))
    }

    /// Create a "whenever one or more [filter] cards leave your graveyard" trigger.
    pub fn cards_leave_your_graveyard(
        filter: ObjectFilter,
        one_or_more: bool,
        during_your_turn: bool,
    ) -> Self {
        Self::new(CardsLeaveYourGraveyardTrigger::new(
            filter,
            one_or_more,
            during_your_turn,
        ))
    }

    /// Create a "when [filter] is exiled" trigger.
    pub fn exiled(filter: ObjectFilter) -> Self {
        Self::new(ZoneChangeTrigger::new().to(Zone::Exile).filter(filter))
    }

    /// Create a "when a card is put into your hand" trigger.
    pub fn card_put_into_hand() -> Self {
        Self::new(
            ZoneChangeTrigger::new()
                .to(Zone::Hand)
                .player(PlayerRelation::You),
        )
    }

    // === Phase/Step Triggers ===

    /// Create delayed "as [player] untaps their permanents" timing.
    pub fn as_permanents_untap(player: PlayerFilter, source_must_be_controlled: bool) -> Self {
        Self::new(AsPermanentsUntapTrigger::new(
            player,
            source_must_be_controlled,
        ))
    }

    /// Create a "at the beginning of [player]'s upkeep" trigger.
    pub fn beginning_of_upkeep(player: PlayerFilter) -> Self {
        Self::new(BeginningOfUpkeepTrigger::new(player))
    }

    /// Create a "at the beginning of [player]'s draw step" trigger.
    pub fn beginning_of_draw_step(player: PlayerFilter) -> Self {
        Self::new(BeginningOfDrawStepTrigger::new(player))
    }

    /// Create a "at the beginning of [player]'s end step" trigger.
    pub fn beginning_of_end_step(player: PlayerFilter) -> Self {
        let model = ironsmith_core::trigger_model::Trigger::beginning_of_end_step(player.clone());
        let mut trigger = Self::new(BeginningOfEndStepTrigger::new(player));
        trigger.retained_model = Some(Arc::new(model));
        trigger
    }

    /// Create an "at the beginning of [player]'s cleanup step" trigger.
    pub fn beginning_of_cleanup_step(player: PlayerFilter) -> Self {
        Self::new(BeginningOfCleanupStepTrigger::new(player))
    }

    /// Create the one-shot "at the beginning of the next cleanup step"
    /// timing used by delayed cleanup instructions.
    pub fn beginning_of_next_cleanup_step(player: PlayerFilter) -> Self {
        Self::new(BeginningOfCleanupStepTrigger::next(player))
    }

    /// Create the Any-player end-step trigger with Oracle's definite
    /// "the end step" surface.
    pub fn beginning_of_the_end_step() -> Self {
        Self::new(BeginningOfEndStepTrigger::the_end_step())
    }

    /// Create the event-qualified current-monarch end-step trigger.
    pub fn beginning_of_monarch_end_step() -> Self {
        Self::new(BeginningOfEndStepTrigger::monarch_end_step())
    }

    /// Create a "at the beginning of combat on [player]'s turn" trigger.
    pub fn beginning_of_combat(player: PlayerFilter) -> Self {
        Self::new(BeginningOfCombatTrigger::new(player))
    }

    /// Create a "at end of combat" trigger.
    pub fn end_of_combat() -> Self {
        Self::new(EndOfCombatTrigger)
    }

    /// Create a "at the beginning of [player]'s precombat main phase" trigger.
    pub fn beginning_of_precombat_main_phase(player: PlayerFilter) -> Self {
        Self::new(BeginningOfMainPhaseTrigger::new(
            player,
            MainPhaseType::Precombat,
        ))
    }

    /// Create a "at the beginning of [player]'s postcombat main phase" trigger.
    pub fn beginning_of_postcombat_main_phase(player: PlayerFilter) -> Self {
        Self::new(BeginningOfMainPhaseTrigger::new(
            player,
            MainPhaseType::Postcombat,
        ))
    }

    pub fn beginning_of_postcombat_main_phase_with_surface(
        player: PlayerFilter,
        surface: ironsmith_core::trigger_model::PostcombatMainPhaseSurface,
    ) -> Self {
        Self::new(BeginningOfMainPhaseTrigger::new_with_postcombat_surface(
            player, surface,
        ))
    }

    /// Create a "at the beginning of [player]'s main phase" trigger (either).
    pub fn beginning_of_main_phase(player: PlayerFilter) -> Self {
        Self::new(BeginningOfMainPhaseTrigger::new(
            player,
            MainPhaseType::Either,
        ))
    }

    pub fn beginning_of_main_phase_with_surface(
        player: PlayerFilter,
        surface: ironsmith_core::trigger_model::MainPhaseSurface,
    ) -> Self {
        Self::new(BeginningOfMainPhaseTrigger::new_with_main_phase_surface(
            player, surface,
        ))
    }

    // === Combat Triggers ===

    /// Create a "when this creature attacks" trigger.
    pub fn this_attacks() -> Self {
        Self::new(ThisAttacksTrigger)
    }

    pub fn condition_qualified(
        trigger: Trigger,
        condition: crate::effect::Condition,
        surface: String,
        stun_counter_reminder_surface: bool,
    ) -> Self {
        let mut qualified = ConditionQualifiedTrigger::new(trigger, condition, surface);
        qualified.stun_counter_reminder_surface = stun_counter_reminder_surface;
        Self::new(qualified)
    }

    /// Create a source attack trigger with an event-time controller-board qualifier.
    pub fn this_attacks_while_you_control(filter: ObjectFilter) -> Self {
        Self::new(ThisAttacksWhileYouControlTrigger::new(filter))
    }

    pub fn this_and_another_attack_different_players() -> Self {
        Self::new(ThisAndAnotherAttackDifferentPlayersTrigger)
    }

    /// Create a "when this creature attacks a player who controls at least N matching permanents" trigger.
    pub fn this_attacks_player_who_controls_at_least(count: usize, filter: ObjectFilter) -> Self {
        Self::new(ThisAttacksPlayerWhoControlsAtLeastTrigger::new(
            count, filter,
        ))
    }

    /// Create a "when this creature attacks the player with the most life or tied for most life" trigger.
    pub fn this_attacks_player_with_most_life() -> Self {
        Self::new(ThisAttacksPlayerWithMostLifeTrigger)
    }

    /// Create a "when this creature attacks and isn't blocked" trigger.
    pub fn this_attacks_and_isnt_blocked() -> Self {
        Self::new(ThisAttacksAndIsntBlockedTrigger)
    }

    /// Create a "when this creature attacks while saddled" trigger.
    pub fn this_attacks_while_saddled() -> Self {
        Self::new(ThisAttacksWhileSaddledTrigger)
    }

    /// Create a "when this creature attacks with another creature with greater power" trigger.
    pub fn this_attacks_with_greater_power() -> Self {
        Self::new(ThisAttacksWithGreaterPowerTrigger)
    }

    /// Create a "when this creature and at least N other creatures attack" trigger.
    pub fn this_attacks_with_n_others(other_count: usize) -> Self {
        Self::new(ThisAttacksWithNOthersTrigger::new(other_count))
    }

    pub fn this_attacks_with_n_others_display_subject(
        other_count: usize,
        display_subject: Option<String>,
    ) -> Self {
        Self::this_attacks_with_n_others_display_subject_and_filter(
            other_count,
            display_subject,
            None,
        )
    }

    pub fn this_attacks_with_n_others_display_subject_and_filter(
        other_count: usize,
        display_subject: Option<String>,
        other_filter: Option<ObjectFilter>,
    ) -> Self {
        Self::new(ThisAttacksWithNOthersTrigger::with_display_subject(
            other_count,
            display_subject,
            other_filter,
        ))
    }

    pub fn this_attacks_with_n_others_display_subject_filter_and_other_surface(
        other_count: usize,
        display_subject: Option<String>,
        other_filter: Option<ObjectFilter>,
        other_surface: bool,
    ) -> Self {
        Self::new(
            ThisAttacksWithNOthersTrigger::with_display_subject_filter_and_other_surface(
                other_count,
                display_subject,
                other_filter,
                other_surface,
            ),
        )
    }

    /// Create a "when this creature and exactly N other creatures attack" trigger.
    pub fn this_attacks_with_exact_n_others(other_count: usize) -> Self {
        Self::new(ThisAttacksWithNOthersTrigger::exact(other_count))
    }

    /// Create a "when [filter] attacks" trigger.
    pub fn attacks(filter: ObjectFilter) -> Self {
        Self::new(AttacksTrigger::new(filter))
    }

    /// Create a "when [filter] attacks and isn't blocked" trigger.
    pub fn attacks_and_isnt_blocked(filter: ObjectFilter) -> Self {
        Self::new(AttacksAndIsntBlockedTrigger::new(filter))
    }

    /// Create a grouped "when one or more [filter] attack and aren't blocked" trigger.
    pub fn attacks_and_isnt_blocked_one_or_more(filter: ObjectFilter) -> Self {
        Self::new(AttacksAndIsntBlockedTrigger::one_or_more(filter))
    }

    /// Create a "when [filter] attacks while saddled" trigger.
    pub fn attacks_while_saddled(filter: ObjectFilter) -> Self {
        Self::new(AttacksWhileSaddledTrigger::new(filter))
    }

    /// Create a "when one or more [filter] attack" trigger.
    pub fn attacks_one_or_more(filter: ObjectFilter) -> Self {
        Self::new(AttacksTrigger::one_or_more(filter))
    }

    /// Create a "when one or more [players] are attacked" trigger.
    pub fn players_attacked_one_or_more(player_filter: PlayerFilter) -> Self {
        Self::new(PlayersAttackedTrigger::one_or_more(player_filter))
    }

    /// Create a grouped trigger for a matching player attacking a typed
    /// player/planeswalker target class.
    pub fn player_attacks_one_or_more(
        attacker: PlayerFilter,
        target: ironsmith_core::AttackTargetRestriction,
    ) -> Self {
        Self::new(PlayerAttacksOneOrMoreTrigger::new(attacker, target))
    }

    /// Create a grouped trigger that fires once for each matching defender a
    /// player attacks with one or more creatures.
    pub fn player_attacks_target_with_one_or_more(
        attacker: PlayerFilter,
        target: ironsmith_core::AttackTargetRestriction,
    ) -> Self {
        Self::new(PlayerAttacksOneOrMoreTrigger::grouped_by_target(
            attacker, target,
        ))
    }

    /// Create a "when N or more [filter] attack" trigger that fires once per declaration.
    pub fn attacks_one_or_more_with_min_total(
        filter: ObjectFilter,
        min_total_attackers: usize,
    ) -> Self {
        Self::new(AttacksTrigger::one_or_more_with_min_total_attackers(
            filter,
            min_total_attackers,
        ))
    }

    /// Create a "whenever [a player] attacks with [N or more] [filter]"
    /// trigger: one per attacking player's declaration group.
    pub fn player_attacks_with_min_total(filter: ObjectFilter, min_total_attackers: usize) -> Self {
        Self::new(AttacksTrigger::per_attacking_player(
            filter,
            min_total_attackers,
        ))
    }

    /// Create a "when exactly N [filter] attack" trigger that fires once per declaration.
    pub fn attacks_one_or_more_with_exact_total(
        filter: ObjectFilter,
        total_attackers: usize,
    ) -> Self {
        Self::new(AttacksTrigger::one_or_more_with_exact_total_attackers(
            filter,
            total_attackers,
        ))
    }

    /// Create a grouped attack trigger constrained by an aggregate
    /// characteristic of the matching attackers.
    pub fn attacks_one_or_more_with_aggregate(
        filter: ObjectFilter,
        metric: crate::effect::ChoiceAggregateMetric,
        comparison: crate::filter::Comparison,
    ) -> Self {
        Self::new(AttacksTrigger::one_or_more_with_aggregate(
            filter, metric, comparison,
        ))
    }

    /// Create a "when [filter] attacks alone" trigger.
    pub fn attacks_player_alone(filter: ObjectFilter) -> Self {
        Self::new(AttacksAloneTrigger::against_player(filter))
    }
    pub fn becomes_blocked_one_or_more(filter: ObjectFilter) -> Self {
        Self::new(BecomesBlockedTrigger::one_or_more(filter))
    }
    pub fn keyword_action_matching_object_one_or_more(
        action: KeywordActionKind,
        player: PlayerFilter,
        filter: ObjectFilter,
    ) -> Self {
        Self::new(KeywordActionTrigger::matching_object(action, player, filter).one_or_more())
    }

    pub fn attacks_alone(filter: ObjectFilter) -> Self {
        Self::new(AttacksAloneTrigger::new(filter))
    }

    /// Create a "when [filter] attacks you or a planeswalker you control" trigger.
    pub fn attacks_you(filter: ObjectFilter) -> Self {
        Self::new(AttacksYouTrigger::new(filter))
    }

    /// Create a "when one or more [filter] attack you or a planeswalker you control" trigger.
    pub fn attacks_you_one_or_more(filter: ObjectFilter) -> Self {
        Self::new(AttacksYouTrigger::one_or_more(filter))
    }

    /// Create a "when this creature blocks" trigger.
    pub fn this_blocks() -> Self {
        Self::new(ThisBlocksTrigger)
    }

    /// Create a "when this creature blocks [filter]" trigger.
    pub fn this_blocks_object(filter: ObjectFilter) -> Self {
        Self::new(ThisBlocksObjectTrigger::new(filter))
    }

    /// Create a grouped "when this creature blocks N or more [filter]" trigger.
    pub fn this_blocks_objects_with_minimum(
        filter: ObjectFilter,
        min_blocked_objects: usize,
    ) -> Self {
        Self::new(ThisBlocksObjectTrigger::with_minimum(
            filter,
            min_blocked_objects,
        ))
    }

    /// Create a "when [filter] blocks" trigger.
    pub fn blocks(filter: ObjectFilter) -> Self {
        Self::new(BlocksTrigger::new(filter))
    }

    /// Create a "when one or more [filter] block" trigger.
    pub fn blocks_one_or_more(filter: ObjectFilter) -> Self {
        Self::new(BlocksTrigger::one_or_more(filter))
    }

    /// Create a per-pair "when [subject] blocks or becomes blocked by
    /// [other]" trigger.
    pub fn blocks_or_becomes_blocked_by_object(subject: ObjectFilter, other: ObjectFilter) -> Self {
        Self::new(BlocksOrBecomesBlockedTrigger::with_other(subject, other))
    }

    /// Create a per-pair "when [blocker] blocks [object] with lesser power" trigger.
    pub fn blocks_object_with_lesser_power(blocker: ObjectFilter, blocked: ObjectFilter) -> Self {
        Self::new(BlocksObjectWithLesserPowerTrigger::new(blocker, blocked))
    }

    /// Create a per-pair "whenever [blocker] blocks [object]" trigger.
    pub fn blocks_object(blocker: ObjectFilter, blocked: ObjectFilter) -> Self {
        Self::new(BlocksObjectWithLesserPowerTrigger::any_power(
            blocker, blocked,
        ))
    }

    /// Create a "when this creature becomes blocked" trigger.
    pub fn this_becomes_blocked() -> Self {
        Self::new(ThisBecomesBlockedTrigger)
    }

    /// Create a "when this creature becomes blocked by [filter]" trigger.
    pub fn this_becomes_blocked_by_object(filter: ObjectFilter) -> Self {
        Self::new(ThisBecomesBlockedByObjectTrigger::new(filter))
    }

    /// Create a per-pair "when [object] becomes blocked by [blocker] with lesser power" trigger.
    pub fn becomes_blocked_by_object_with_lesser_power(
        blocked: ObjectFilter,
        blocker: ObjectFilter,
    ) -> Self {
        Self::new(BecomesBlockedByObjectWithLesserPowerTrigger::new(
            blocked, blocker,
        ))
    }

    /// Create a "when [filter] becomes blocked" trigger.
    pub fn becomes_blocked(filter: ObjectFilter) -> Self {
        Self::new(BecomesBlockedTrigger::new(filter))
    }

    /// Create a "when [filter] blocks or becomes blocked" trigger.
    pub fn blocks_or_becomes_blocked(filter: ObjectFilter) -> Self {
        Self::new(BlocksOrBecomesBlockedTrigger::new(filter))
    }

    /// Create a "when this creature blocks or becomes blocked" trigger.
    pub fn this_blocks_or_becomes_blocked() -> Self {
        Self::either(Self::this_blocks(), Self::this_becomes_blocked())
    }

    /// Create a "when this creature deals combat damage to [player]" trigger.
    pub fn this_deals_combat_damage_to_player(player: PlayerFilter) -> Self {
        Self::new(ThisDealsCombatDamageToPlayerTrigger::new(player))
    }

    /// Create a combat-damage trigger while preserving how the source was
    /// named in the authored text.
    pub fn this_deals_combat_damage_to_player_with_surface(
        player: PlayerFilter,
        surface: crate::target::SourceReferenceSurface,
    ) -> Self {
        Self::new(ThisDealsCombatDamageToPlayerTrigger::with_source_surface(
            player, surface,
        ))
    }

    /// Create a "when this creature deals combat damage" trigger.
    pub fn this_deals_combat_damage() -> Self {
        Self::new(ThisDealsDamageTrigger::new().combat_only())
    }

    /// Create a "when this creature deals combat damage to [filter]" trigger.
    pub fn this_deals_combat_damage_to(filter: ObjectFilter) -> Self {
        Self::new(ThisDealsDamageToTrigger::combat_only(filter))
    }

    /// Create a "when [filter] deals combat damage to [player]" trigger.
    pub fn deals_combat_damage_to_player(filter: ObjectFilter, player: PlayerFilter) -> Self {
        Self::new(DealsCombatDamageToPlayerTrigger::new(filter, player))
    }

    pub fn deals_combat_damage_per_source_controller(filter: ObjectFilter, player: PlayerFilter,
        each_damaged_player: bool) -> Self {
        Self::new(DealsCombatDamageToPlayerTrigger::per_source_controller(filter, player, each_damaged_player))
    }

    /// Create a "when one or more [filter] deal combat damage to [player]" trigger.
    pub fn deals_combat_damage_to_player_one_or_more(
        filter: ObjectFilter,
        player: PlayerFilter,
    ) -> Self {
        Self::new(DealsCombatDamageToPlayerTrigger::one_or_more(
            filter, player,
        ))
    }

    pub fn players_are_dealt_combat_damage_one_or_more(
        player: PlayerFilter,
        during_your_turn: bool,
    ) -> Self {
        Self::new(DealsCombatDamageToPlayerTrigger::recipient_passive(
            player,
            during_your_turn,
        ))
    }

    /// Create a "whenever one or more [filter] deal combat damage to a
    /// player" trigger: once for each damaged player.
    pub fn deals_combat_damage_to_each_player_one_or_more(
        filter: ObjectFilter,
        player: PlayerFilter,
    ) -> Self {
        Self::new(DealsCombatDamageToPlayerTrigger::one_or_more_each_player(
            filter, player,
        ))
    }

    /// Create a "when [filter] deals combat damage" trigger.
    pub fn deals_combat_damage(filter: ObjectFilter) -> Self {
        Self::new(DealsDamageTrigger::combat_only(filter))
    }

    /// Create a "when [source-filter] deals combat damage to [target-filter]" trigger.
    pub fn deals_combat_damage_to(
        source_filter: ObjectFilter,
        target_filter: ObjectFilter,
    ) -> Self {
        Self::new(DealsDamageToTrigger::combat_only(
            source_filter,
            target_filter,
        ))
    }

    /// Create a "when this permanent deals damage" trigger.
    pub fn this_deals_damage() -> Self {
        Self::new(ThisDealsDamageTrigger::new())
    }

    /// Create a qualified "when this permanent deals damage to a player" trigger.
    pub fn this_deals_damage_to_player(
        player: PlayerFilter,
        amount: Option<crate::filter::Comparison>,
    ) -> Self {
        let mut trigger = ThisDealsDamageTrigger::new().with_player_filter(player);
        if let Some(amount) = amount {
            trigger = trigger.with_amount(amount);
        }
        Self::new(trigger)
    }

    /// Create a "when this permanent deals damage to [filter]" trigger.
    pub fn this_deals_damage_to(filter: ObjectFilter) -> Self {
        Self::new(ThisDealsDamageToTrigger::new(filter))
    }

    /// Create a "when [filter] deals damage" trigger.
    pub fn deals_damage(filter: ObjectFilter) -> Self {
        Self::deals_damage_with_source_surface(
            filter,
            ironsmith_core::trigger_model::DamageSourceSurface::Filter,
        )
    }

    pub fn deals_damage_with_source_surface(
        filter: ObjectFilter,
        source_surface: ironsmith_core::trigger_model::DamageSourceSurface,
    ) -> Self {
        Self::new(DealsDamageTrigger::with_source_surface(
            filter,
            source_surface,
        ))
    }

    /// Create a "when [filter] deals damage to [player]" trigger.
    pub fn deals_damage_to_player(filter: ObjectFilter, damaged_player: PlayerFilter) -> Self {
        Self::deals_damage_to_player_with_source_surface(
            filter,
            damaged_player,
            ironsmith_core::trigger_model::DamageSourceSurface::Filter,
        )
    }

    pub fn deals_damage_to_player_with_source_surface(
        filter: ObjectFilter,
        damaged_player: PlayerFilter,
        source_surface: ironsmith_core::trigger_model::DamageSourceSurface,
    ) -> Self {
        Self::new(DealsDamageTrigger::to_player(
            filter,
            damaged_player,
            source_surface,
        ))
    }

    /// Create a "when [source-filter] deals damage to [target-filter]" trigger.
    pub fn deals_damage_to(source_filter: ObjectFilter, target_filter: ObjectFilter) -> Self {
        Self::deals_damage_to_with_source_surface(
            source_filter,
            target_filter,
            ironsmith_core::trigger_model::DamageSourceSurface::Filter,
        )
    }

    pub fn deals_damage_to_with_source_surface(
        source_filter: ObjectFilter,
        target_filter: ObjectFilter,
        source_surface: ironsmith_core::trigger_model::DamageSourceSurface,
    ) -> Self {
        Self::new(DealsDamageToTrigger::with_source_surface(
            source_filter,
            target_filter,
            source_surface,
        ))
    }

    /// "Whenever <source> deals noncombat damage to <object> equal to that
    /// object's toughness" (Taii Wakeen): the ordinary damage trigger with
    /// its event qualifications.
    pub fn deals_damage_to_qualified(
        source_filter: ObjectFilter,
        target_filter: ObjectFilter,
        source_surface: ironsmith_core::trigger_model::DamageSourceSurface,
        noncombat_only: bool,
        amount_equals_target_toughness: bool,
    ) -> Self {
        let mut trigger =
            DealsDamageToTrigger::with_source_surface(source_filter, target_filter, source_surface);
        trigger.noncombat_only = noncombat_only;
        trigger.amount_equals_target_toughness = amount_equals_target_toughness;
        Self::new(trigger)
    }

    /// "Whenever <source> deals damage to that <object>": the damaged object
    /// must be one of the damage source's own targets (CR 115.1).
    pub fn deals_damage_to_source_target(
        source_filter: ObjectFilter,
        target_filter: ObjectFilter,
    ) -> Self {
        Self::new(DealsDamageToTrigger::source_target_recipient(
            source_filter,
            target_filter,
        ))
    }

    pub fn deals_exact_damage_to_object_or_player_with_source_surface(
        source_filter: ObjectFilter,
        object_filter: ObjectFilter,
        player_filter: PlayerFilter,
        player_first: bool,
        amount: u32,
        source_surface: ironsmith_core::trigger_model::DamageSourceSurface,
    ) -> Self {
        Self::new(DealsExactDamageToObjectOrPlayerTrigger::new(
            source_filter,
            object_filter,
            player_filter,
            player_first,
            amount,
            source_surface,
        ))
    }

    /// Create a "when [filter] deals noncombat damage to [player]" trigger.
    pub fn deals_noncombat_damage_to_player(
        filter: ObjectFilter,
        damaged_player: PlayerFilter,
    ) -> Self {
        Self::deals_noncombat_damage_to_player_with_source_surface(
            filter,
            damaged_player,
            ironsmith_core::trigger_model::DamageSourceSurface::Filter,
        )
    }

    pub fn deals_noncombat_damage_to_player_with_source_surface(
        filter: ObjectFilter,
        damaged_player: PlayerFilter,
        source_surface: ironsmith_core::trigger_model::DamageSourceSurface,
    ) -> Self {
        Self::new(DealsDamageTrigger::noncombat_to_player(
            filter,
            damaged_player,
            source_surface,
        ))
    }

    // === Life/Damage Triggers ===

    /// Create a "whenever you gain life" trigger.
    pub fn you_gain_life() -> Self {
        Self::new(YouGainLifeTrigger::new())
    }

    /// Create a "whenever [filter] causes you to gain life" trigger.
    pub fn you_gain_life_caused_by(source: ObjectFilter) -> Self {
        Self::new(YouGainLifeTrigger::caused_by(source))
    }

    /// Create a "whenever you gain life during [player]'s turn" trigger.
    pub fn you_gain_life_during_turn(during_turn: PlayerFilter) -> Self {
        Self::new(YouGainLifeTrigger::during_turn(during_turn))
    }

    /// Create a "whenever you lose life" trigger.
    pub fn you_lose_life() -> Self {
        Self::new(YouLoseLifeTrigger)
    }

    /// Create a "whenever [player] loses life" trigger.
    pub fn player_pays_life(player: PlayerFilter) -> Self {
        Self::new(life_damage::PlayerPaysLifeTrigger::new(player))
    }
    pub fn player_loses_life(player: PlayerFilter) -> Self {
        Self::new(PlayerLosesLifeTrigger::new(player))
    }

    pub fn players_lose_life_one_or_more(player: PlayerFilter) -> Self {
        Self::new(PlayerLosesLifeTrigger::one_or_more(player))
    }

    /// "Whenever one or more opponents each lose exactly N life" trigger.
    pub fn opponents_each_lose_exact_life(amount: u32) -> Self {
        Self::new(PlayerLosesLifeTrigger::exact_amount(
            PlayerFilter::Opponent,
            amount,
        ))
    }

    /// Create a "whenever [player] loses the game" trigger.
    pub fn player_loses_game(player: PlayerFilter) -> Self {
        Self::new(PlayerLosesGameTrigger::new(player))
    }

    /// Create a "whenever [player] loses life during [turn-filter]'s turn" trigger.
    pub fn player_loses_life_during_turn(player: PlayerFilter, during_turn: PlayerFilter) -> Self {
        Self::new(PlayerLosesLifeTrigger::during_turn(player, during_turn))
    }

    pub fn spell_countered(filter: Option<ObjectFilter>, controller: PlayerFilter) -> Self {
        Self::new(SpellCounteredTrigger::new(filter, controller))
    }

    /// Create a "when [target] is dealt damage" trigger.
    pub fn damage_received(
        target: ChooseSpec,
        combat: Option<bool>,
        minimum: Option<u32>,
        single_source: bool,
    ) -> Self {
        Self::new(IsDealtDamageTrigger {
            target,
            combat_only: combat == Some(true),
            noncombat_only: combat == Some(false),
            excess_only: false,
            minimum,
            single_source,
        })
    }
    pub fn is_dealt_damage(target: ChooseSpec) -> Self {
        Self::new(IsDealtDamageTrigger::new(target))
    }

    /// Create a "when [target] is dealt combat damage" trigger.
    pub fn is_dealt_combat_damage(target: ChooseSpec) -> Self {
        Self::new(IsDealtDamageTrigger::combat_only(target))
    }

    /// Create a "whenever [target] is dealt excess [combat] damage" trigger.
    pub fn is_dealt_excess_damage(target: ChooseSpec, combat_only: bool) -> Self {
        Self::new(IsDealtDamageTrigger::excess(target, combat_only))
    }

    /// Create a "whenever [target] is dealt excess noncombat damage" trigger.
    pub fn is_dealt_excess_noncombat_damage(target: ChooseSpec) -> Self {
        Self::new(IsDealtDamageTrigger::excess_noncombat(target))
    }

    // === Spell/Ability Triggers ===

    /// Create a "when [player] casts a spell" trigger.
    pub fn spell_cast(filter: Option<ObjectFilter>, caster: PlayerFilter) -> Self {
        Self::new(SpellCastTrigger::new(filter, caster))
    }

    /// Create a spell-cast trigger that also proves a same-named card exists
    /// in a specified player's zone when the cast event happens.
    pub fn spell_cast_same_name_card_in_zone(
        filter: Option<ObjectFilter>,
        caster: PlayerFilter,
        zone: crate::zone::Zone,
        owner: PlayerFilter,
    ) -> Self {
        Self::new(SpellCastTrigger::new(filter, caster).with_same_name_card_in_zone(zone, owner))
    }

    /// Create a passive ordinal trigger such as "when the fourth spell of a
    /// turn is cast." The ordinal counts spells cast by all players.
    pub fn nth_spell_of_turn_cast(spell_number: u32) -> Self {
        Self::new(SpellCastTrigger::nth_spell_of_turn(spell_number))
    }

    /// Create a qualified spell-cast trigger.
    pub fn spell_cast_qualified(
        filter: Option<ObjectFilter>,
        caster: PlayerFilter,
        timing: Option<ironsmith_core::TriggerTimingRestriction>,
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

    /// Create a qualified spell-cast trigger with cast-payment provenance.
    pub fn spell_cast_qualified_with_mana_source(
        filter: Option<ObjectFilter>,
        mana_source_filter: Option<ObjectFilter>,
        caster: PlayerFilter,
        timing: Option<ironsmith_core::TriggerTimingRestriction>,
        during_turn: Option<PlayerFilter>,
        min_spells_this_turn: Option<u32>,
        exact_spells_this_turn: Option<u32>,
        from_not_hand: bool,
    ) -> Self {
        Self::new(
            SpellCastTrigger::qualified(
                filter,
                caster,
                timing,
                during_turn,
                min_spells_this_turn,
                exact_spells_this_turn,
                from_not_hand,
            )
            .with_mana_source_filter(mana_source_filter),
        )
    }

    /// Create a "when [player] copies a spell" trigger.
    pub fn spell_resolves(controller: PlayerFilter) -> Self {Self::new(SpellResolvesTrigger::new(controller))}

    pub fn spell_copied(filter: Option<ObjectFilter>, copier: PlayerFilter) -> Self {
        Self::new(SpellCopiedTrigger::new(filter, copier))
    }

    /// Create a "when you cast this spell" trigger.
    pub fn you_cast_this_spell() -> Self {
        Self::new(YouCastThisSpellTrigger)
    }

    /// Create a "when [filter] ability is activated" trigger.
    pub fn ability_activated(filter: ObjectFilter) -> Self {
        Self::new(AbilityActivatedTrigger::new(
            PlayerFilter::Any,
            filter,
            false,
        ))
    }

    /// Create a "whenever another ability triggers" trigger.
    pub fn another_ability_triggers() -> Self {
        Self::new(AbilityTriggeredTrigger::new(true))
    }

    /// Create a generic "whenever an ability triggers" trigger.
    pub fn ability_triggers() -> Self {
        Self::new(AbilityTriggeredTrigger::new(false))
    }

    /// Create a trigger on an ability with a qualified source and cause.
    pub fn ability_triggered_qualified(
        another: bool,
        source_filter: Option<ObjectFilter>,
        caused_by_source_entering: bool,
    ) -> Self {
        Self::new(AbilityTriggeredTrigger::new_qualified(
            another,
            source_filter,
            caused_by_source_entering,
        ))
    }

    /// "Whenever a permanent entering causes a triggered ability to trigger"
    /// (Strict Proctor).
    pub fn ability_triggered_by_permanent_entering() -> Self {
        Self::new(
            AbilityTriggeredTrigger::new_qualified(false, None, false)
                .with_caused_by_permanent_entering(true),
        )
    }

    /// "Whenever a creature you control attacking causes a triggered ability
    /// of that creature to trigger".
    pub fn ability_triggered_by_source_attacking(source_filter: ObjectFilter) -> Self {
        Self::new(
            AbilityTriggeredTrigger::new_qualified(false, Some(source_filter), false)
                .with_caused_by_source_attacking(true),
        )
    }

    /// Create a qualified "when [player] activates [ability]" trigger.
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
        Self::new(
            AbilityActivatedTrigger::new(activator, filter, non_mana_only)
                .loyalty_only(loyalty_only)
                .activation_cost_has_tap(activation_cost_has_tap),
        )
    }

    /// Create a "whenever [player] plays [land filter]" trigger.
    pub fn player_plays_land(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self::new(PlayerPlaysLandTrigger::new(player, filter))
    }

    /// Create a "whenever [player] searches a library" trigger.
    pub fn player_searches_library(player: PlayerFilter) -> Self {
        Self::new(PlayerSearchesLibraryTrigger::new(player))
    }

    /// Create a "whenever [player] shuffles their library" trigger.
    pub fn player_shuffles_library(
        player: PlayerFilter,
        caused_by_effect: bool,
        source_controller_shuffles: bool,
    ) -> Self {
        Self::new(PlayerShufflesLibraryTrigger::new(
            player,
            caused_by_effect,
            source_controller_shuffles,
        ))
    }

    pub fn player_reveals_card(
        player: PlayerFilter,
        filter: ObjectFilter,
        from_source: bool,
    ) -> Self {
        Self::new(PlayerRevealsCardTrigger::new(player, filter, from_source))
    }

    /// Create a "whenever [player] gives a gift" trigger.
    pub fn player_gives_gift(player: PlayerFilter) -> Self {
        Self::new(PlayerGivesGiftTrigger::new(player))
    }

    /// Create a trigger for mana produced by a matching source.
    pub fn player_adds_mana_from_source(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self::new(ManaFromSourceTrigger { player, filter })
    }
    /// Create a "whenever [player] taps [filter] for mana" trigger.
    pub fn player_taps_for_mana(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self::new(TapForManaTrigger::new(player, filter))
    }

    /// Create a "whenever [player] rolls [result]" trigger.
    pub fn player_rolls_planar_die(player: PlayerFilter) -> Self {
        Self::new(other::PlayerRollsPlanarDieTrigger(player))
    }

    pub fn player_rolls_to_visit_attractions(player: PlayerFilter) -> Self {
        Self::new(PlayerRollsDieTrigger::for_attraction_visit(player))
    }
    pub fn player_rolls_result(player: PlayerFilter, result: u32) -> Self {
        Self::new(PlayerRollsResultTrigger::new(player, result))
    }

    /// Create a "whenever [player] rolls a die's highest natural result" trigger.
    pub fn player_rolls_highest_natural_result(player: PlayerFilter) -> Self {
        Self::new(PlayerRollsHighestNaturalResultTrigger::new(player))
    }

    /// Create a "whenever [player] rolls a die" trigger.
    pub fn player_rolls_die(player: PlayerFilter) -> Self {
        Self::new(PlayerRollsDieTrigger::new(player))
    }

    /// Create a die-roll trigger while preserving whether Oracle grouped the
    /// roll as "one or more dice".
    pub fn player_rolls_die_with_surface(player: PlayerFilter, one_or_more: bool) -> Self {
        Self::new(PlayerRollsDieTrigger::with_surface(player, one_or_more))
    }

    /// Create a "whenever [player] wins/loses a coin flip" trigger.
    pub fn player_coin_flip_result(player: PlayerFilter, won: bool) -> Self {
        Self::new(PlayerCoinFlipResultTrigger::new(player, won))
    }

    /// Create a "whenever mana is added to [player]'s mana pool" trigger.
    pub fn mana_added(player: PlayerFilter) -> Self {
        Self::new(ManaAddedTrigger::new(player))
    }

    /// Create a "when this permanent becomes the target of a spell or ability" trigger.
    pub fn state_based_objects(filter: ObjectFilter, display: String) -> Self {
        Self::new(StateTrigger::matching_objects(filter, display))
    }

    pub fn stack_object_added() -> Self {
        Self::new(spell_ability::StackObjectAddedTrigger)
    }

    pub fn becomes_targeted() -> Self {
        Self::new(BecomesTargetedTrigger)
    }

    /// Create a "when [filter] becomes the target of a spell or ability" trigger.
    pub fn becomes_targeted_object(filter: ObjectFilter) -> Self {
        Self::new(BecomesTargetedObjectTrigger::new(filter))
    }

    /// Create a "when this permanent becomes the target of [spell filter]" trigger.
    pub fn becomes_targeted_by_spell(filter: ObjectFilter) -> Self {
        Self::new(BecomesTargetedBySpellTrigger::new(filter))
    }

    /// Create a "when this permanent becomes the target of [stack-object filter]" trigger.
    pub fn becomes_targeted_by_stack_object(filter: ObjectFilter) -> Self {
        Self::new(BecomesTargetedByStackObjectTrigger::new(filter))
    }

    /// Create a "when [target] becomes the target of [stack-object filter]" trigger.
    pub fn becomes_targeted_object_by_stack_object(
        target_filter: ObjectFilter,
        source_filter: ObjectFilter,
    ) -> Self {
        Self::new(BecomesTargetedObjectByStackObjectTrigger::new(
            target_filter,
            source_filter,
        ))
    }

    /// Create a "when [target] becomes the target of a spell or ability [player] controls" trigger.
    pub fn becomes_targeted_by_source_controller(
        target_filter: ObjectFilter,
        source_controller: PlayerFilter,
    ) -> Self {
        Self::new(BecomesTargetedBySourceControllerTrigger::new(
            target_filter,
            source_controller,
        ))
    }

    /// Create a "when [player] or [target] becomes the target of a spell or ability [player] controls" trigger.
    pub fn player_or_object_becomes_targeted_by_source_controller(
        player_filter: PlayerFilter,
        object_filter: ObjectFilter,
        source_controller: PlayerFilter,
        source_kind: ironsmith_core::filter_model::StackObjectKind,
        once_per_stack_object: bool,
    ) -> Self {
        Self::new(
            PlayerOrObjectBecomesTargetedBySourceControllerTrigger::new(
                player_filter,
                object_filter,
                source_controller,
            )
            .with_source_kind(source_kind)
            .with_once_per_stack_object(once_per_stack_object),
        )
    }

    // === Card Triggers ===

    /// Create a "whenever you draw a card" trigger (fires once per card drawn).
    pub fn you_draw_card() -> Self {
        Self::new(PlayerDrawsCardTrigger::per_card(PlayerFilter::You))
    }

    /// Create a "whenever you draw one or more cards" trigger (fires once per draw action).
    pub fn you_draw_cards() -> Self {
        Self::new(PlayerDrawsCardTrigger::new(PlayerFilter::You))
    }

    /// Create a "whenever a player draws a card" trigger.
    pub fn player_draws_card(player: PlayerFilter) -> Self {
        Self::new(PlayerDrawsCardTrigger::per_card(player))
    }

    /// Create a "whenever [player] draws a card, if it isn't [turn player's] turn" trigger.
    pub fn player_draws_card_not_during_turn(
        player: PlayerFilter,
        during_turn: PlayerFilter,
    ) -> Self {
        Self::new(PlayerDrawsCardTrigger::not_during_turn(player, during_turn))
    }

    /// Create a "whenever [player] draws a card except the first one they draw in each of their draw steps" trigger.
    pub fn player_draws_card_except_first_in_draw_step(player: PlayerFilter) -> Self {
        Self::new(PlayerDrawsCardExceptFirstInDrawStepTrigger::new(player))
    }

    /// Create a "whenever [player] draws a card except during their draw step" trigger.
    pub fn player_draws_card_outside_own_draw_step(player: PlayerFilter) -> Self {
        Self::new(PlayerDrawsCardExceptFirstInDrawStepTrigger::outside_own_draw_step(player))
    }

    /// Create a "whenever a player draws one or more cards" trigger.
    pub fn player_draws_cards(player: PlayerFilter) -> Self {
        Self::new(PlayerDrawsCardTrigger::new(player))
    }

    /// Create a "whenever [player] draws their Nth card each turn" trigger.
    pub fn player_draws_nth_card_each_turn(player: PlayerFilter, card_number: u32) -> Self {
        Self::new(PlayerDrawsNthCardEachTurnTrigger::new(player, card_number))
    }

    /// Create a trigger for any of the specified numbered draws each turn.
    pub fn player_draws_numbered_cards_each_turn(
        player: PlayerFilter,
        card_numbers: impl IntoIterator<Item = u32>,
    ) -> Self {
        Self::new(PlayerDrawsNumberedCardsEachTurnTrigger::new(
            player,
            card_numbers,
        ))
    }

    /// Create a "whenever you discard a card" trigger.
    pub fn you_discard_card() -> Self {
        Self::new(YouDiscardCardTrigger::new(PlayerFilter::You, None))
    }

    /// Create a "whenever [player] discards a [filter] card" trigger.
    pub fn player_discards_card(player: PlayerFilter, filter: Option<ObjectFilter>) -> Self {
        Self::new(YouDiscardCardTrigger::new(player, filter))
    }

    pub fn player_discards_cards(player: PlayerFilter, filter: Option<ObjectFilter>) -> Self {
        Self::new(YouDiscardCardTrigger::new(player, filter).one_or_more())
    }

    pub fn player_discards_card_caused_by_controller(
        player: PlayerFilter,
        filter: Option<ObjectFilter>,
        cause_controller: PlayerFilter,
        effect_like_only: bool,
    ) -> Self {
        let mut trigger =
            YouDiscardCardTrigger::new(player, filter).caused_by_controller(cause_controller);
        if effect_like_only {
            trigger = trigger.effect_like_only();
        }
        Self::new(trigger)
    }

    /// Create a "whenever a card is put into your graveyard" trigger.
    pub fn card_put_into_your_graveyard() -> Self {
        Self::new(CardPutIntoYourGraveyardTrigger)
    }

    // === Counter Triggers ===

    /// Create a "when a counter is put on [filter]" trigger.
    pub fn counter_put_on(filter: ObjectFilter) -> Self {
        Self::new(CounterPutOnTrigger::new(filter))
    }

    /// Create a trigger for the event that crosses the Nth counter of a
    /// particular type on a matching permanent.
    pub fn nth_counter_put_on(
        filter: ObjectFilter,
        counter_type: CounterType,
        counter_number: u32,
    ) -> Self {
        Self::new(
            CounterPutOnTrigger::new(filter)
                .counter_type(counter_type)
                .counter_number(counter_number),
        )
    }

    /// Create a "when [player] gets counters" trigger.
    pub fn player_gets_counters(player: PlayerFilter) -> Self {
        Self::new(PlayerGetsCountersTrigger::new(player))
    }

    /// Create a "when a counter is removed from [filter]" trigger.
    pub fn counter_removed_from(filter: ObjectFilter) -> Self {
        Self::new(CounterRemovedFromTrigger::new(filter))
    }

    /// Create a saga chapter trigger for specific chapters.
    pub fn saga_chapter(chapters: Vec<u32>) -> Self {
        Self::new(SagaChapterTrigger::new(chapters))
    }

    /// Create a dungeon room ability trigger (CR 309.4c).
    pub fn dungeon_room(room: impl Into<String>, leads_to: Vec<String>) -> Self {
        Self::new(DungeonRoomTrigger::new(room, leads_to))
    }

    /// Create a trigger for a final Saga chapter ability resolving.
    pub fn final_chapter_ability_resolved(filter: ObjectFilter) -> Self {
        Self::new(FinalChapterAbilityResolvedTrigger::new(filter))
    }

    /// Create a trigger for a final Saga chapter ability triggering.
    pub fn final_chapter_ability_triggers(filter: ObjectFilter) -> Self {
        Self::new(FinalChapterAbilityTriggersTrigger::new(filter))
    }

    // === Other Triggers ===

    /// Create a "when this permanent becomes tapped" trigger.
    pub fn becomes_tapped() -> Self {
        Self::new(BecomesTappedTrigger)
    }

    /// Create a "when this permanent becomes untapped" trigger.
    pub fn becomes_untapped() -> Self {
        Self::new(BecomesUntappedTrigger)
    }

    /// Create a "when [filter] becomes tapped" trigger.
    pub fn permanent_becomes_tapped(filter: ObjectFilter) -> Self {
        Self::new(PermanentBecomesTappedTrigger::new(filter))
    }

    pub fn permanent_tapped_to_pay_cost(filter: ObjectFilter, cost_kind: ironsmith_core::OptionalCostKind) -> Self {
        Self::new(PermanentBecomesTappedTrigger { filter, one_or_more: false, cost_kind: Some(cost_kind) })
    }

    pub fn permanent_becomes_tapped_one_or_more(filter: ObjectFilter) -> Self {
        Self::new(PermanentBecomesTappedTrigger {
            cost_kind: None,
            filter,
            one_or_more: true,
        })
    }

    pub fn permanent_becomes_untapped(filter: ObjectFilter, one_or_more: bool) -> Self {
        Self::new(PermanentBecomesUntappedTrigger {
            filter,
            one_or_more,
        })
    }

    /// Create a "when a player sacrifices [filter]" trigger.
    pub fn player_sacrifices(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self::player_sacrifices_with_surface(player, filter, false)
    }

    pub fn player_sacrifices_with_surface(
        player: PlayerFilter,
        filter: ObjectFilter,
        one_or_more_surface: bool,
    ) -> Self {
        Self::new(
            PlayerSacrificesTrigger::new(player, filter)
                .with_one_or_more_surface(one_or_more_surface),
        )
    }

    pub fn permanent_sacrificed(filter: ObjectFilter) -> Self {
        Self::new(PermanentSacrificedTrigger { filter })
    }

    pub fn permanent_destroyed(filter: ObjectFilter) -> Self {
        Self::new(PermanentDestroyedTrigger { filter })
    }

    /// Create a "whenever [player] creates [tokens]" trigger.
    pub fn tokens_created(player: PlayerFilter, filter: ObjectFilter, one_or_more: bool) -> Self {
        Self::new(TokensCreatedTrigger::new(player, filter, one_or_more))
    }

    /// Create a "at the beginning of each player's turn" trigger.
    pub fn each_players_turn() -> Self {
        Self::new(EachPlayersTurnTrigger)
    }

    /// Create a "when this permanent transforms" trigger.
    pub fn transforms() -> Self {
        Self::transforms_with_destination(None)
    }

    /// "Whenever a permanent you control transforms": any matching permanent.
    pub fn permanent_mutates(filter: ObjectFilter) -> Self {
        Self::new(PermanentMutatesTrigger { filter })
    }
    pub fn player_turns_face_up(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self::new(PermanentTurnedFaceUpTrigger {
            filter,
            player: Some(player),
        })
    }
    pub fn permanent_transforms_into(filter: ObjectFilter, destination: ObjectFilter) -> Self {
        Self::new(
            TransformsTrigger::new()
                .permanent_filter(filter)
                .destination_filter(destination),
        )
    }
    pub fn permanent_transforms(filter: crate::target::ObjectFilter) -> Self {
        Self::new(TransformsTrigger::new().permanent_filter(filter))
    }

    /// Create a transform trigger that may require the destination face name.
    pub fn transforms_with_destination(destination_name: Option<String>) -> Self {
        Self::new(TransformsTrigger::new().destination_name(destination_name))
    }

    /// Create a transform trigger preserving the parsed source-reference surface.
    pub fn transforms_with_surface(surface: crate::target::SourceReferenceSurface) -> Self {
        Self::transforms_with_surface_and_destination(surface, None)
    }

    /// Create a transform trigger preserving the parsed source surface and destination face.
    pub fn transforms_with_surface_and_destination(
        surface: crate::target::SourceReferenceSurface,
        destination_name: Option<String>,
    ) -> Self {
        Self::new(
            TransformsTrigger::new()
                .this_surface(surface)
                .destination_name(destination_name),
        )
    }

    /// Create a "when this creature becomes monstrous" trigger.
    pub fn this_becomes_monstrous() -> Self {
        Self::new(ThisEventObjectTrigger::new(
            EventKind::BecameMonstrous,
            "When this creature becomes monstrous",
        ))
    }

    /// Create a "whenever a mana ability of this creature resolves" trigger.
    pub fn source_mana_ability_resolves() -> Self {
        Self::new(SourceManaAbilityResolvesTrigger::new())
    }

    /// Create a "when this phases out" trigger.
    pub fn this_phases_out() -> Self {
        Self::new(ThisEventObjectTrigger::new(
            EventKind::PermanentPhasedOut,
            "When this phases out",
        ))
    }

    /// Create a "when this creature mutates" trigger.
    pub fn this_mutates() -> Self {
        Self::new(ThisEventObjectTrigger::new(
            EventKind::Mutated,
            "When this creature mutates",
        ))
    }

    /// Create a "when this permanent is turned face up" trigger.
    pub fn this_is_turned_face_up() -> Self {
        Self::new(ThisEventObjectTrigger::new(
            EventKind::TurnedFaceUp,
            "When this permanent is turned face up",
        ))
    }

    /// Create a "when [filter] is turned face up" trigger.
    pub fn turned_face_up(filter: ObjectFilter) -> Self {
        Self::new(PermanentTurnedFaceUpTrigger::new(filter))
    }

    /// Create a "whenever players finish voting" trigger.
    ///
    /// This is represented as a keyword-action trigger on "vote".
    pub fn players_finish_voting() -> Self {
        Self::keyword_action(crate::events::KeywordActionKind::Vote, PlayerFilter::Any)
    }

    /// Create a "whenever day becomes night or night becomes day" trigger.
    pub fn day_night_changed() -> Self {
        Self::new(EventKindTrigger::new(
            EventKind::DayNightChanged,
            "Whenever day becomes night or night becomes day",
        ))
    }

    /// Create a "whenever damage is prevented" trigger (CR 615.13).
    pub fn damage_prevented() -> Self {
        Self::new(EventKindTrigger::new(
            EventKind::DamagePrevented,
            "Whenever damage is prevented",
        ))
    }

    /// Create a "whenever [player] [keyword action]" trigger.
    pub fn keyword_action(action: crate::events::KeywordActionKind, player: PlayerFilter) -> Self {
        Self::new(KeywordActionTrigger::new(action, player))
    }

    /// Create a "whenever [player] [keyword action] during your turn" trigger.
    pub fn keyword_action_during_your_turn(
        action: crate::events::KeywordActionKind,
        player: PlayerFilter,
    ) -> Self {
        Self::new(KeywordActionTrigger::new(action, player).during_your_turn())
    }

    /// Create a "whenever [player] [keyword action] [matching object]" trigger.
    pub fn keyword_action_matching_object(
        action: crate::events::KeywordActionKind,
        player: PlayerFilter,
        filter: ObjectFilter,
    ) -> Self {
        Self::new(KeywordActionTrigger::matching_object(
            action, player, filter,
        ))
    }

    /// Create a turn-qualified "whenever [player] [keyword action] [matching object]" trigger.
    pub fn keyword_action_matching_object_during_your_turn(
        action: crate::events::KeywordActionKind,
        player: PlayerFilter,
        filter: ObjectFilter,
    ) -> Self {
        Self::new(KeywordActionTrigger::matching_object(action, player, filter).during_your_turn())
    }

    /// Create a "whenever [matching source] [keyword action] [tagged matching object]" trigger.
    pub fn keyword_action_matching_source_and_tagged_object(
        action: crate::events::KeywordActionKind,
        player: PlayerFilter,
        source_filter: ObjectFilter,
        object_tag: TagKey,
        object_filter: ObjectFilter,
    ) -> Self {
        Self::new(KeywordActionTrigger::matching_source_and_tagged_object(
            action,
            player,
            source_filter,
            object_tag,
            object_filter,
        ))
    }

    /// Create a phase-qualified "whenever [matching source] [keyword action] [tagged matching object]" trigger.
    pub fn keyword_action_matching_source_and_tagged_object_during_your_main_phase(
        action: crate::events::KeywordActionKind,
        player: PlayerFilter,
        source_filter: ObjectFilter,
        object_tag: TagKey,
        object_filter: ObjectFilter,
    ) -> Self {
        Self::new(
            KeywordActionTrigger::matching_source_and_tagged_object(
                action,
                player,
                source_filter,
                object_tag,
                object_filter,
            )
            .during_your_main_phase(),
        )
    }

    /// Create a "whenever [player] [keyword action] this card" trigger.
    pub fn keyword_action_from_source(
        action: crate::events::KeywordActionKind,
        player: PlayerFilter,
    ) -> Self {
        Self::new(KeywordActionTrigger::from_source(action, player))
    }

    /// Create a "when this Class becomes level N" trigger (CR 716.2a).
    pub fn class_becomes_level(level: u32) -> Self {
        Self::new(crate::triggers::other::ClassBecomesLevelTrigger::new(level))
    }

    /// Create a "whenever [player] expend N" trigger.
    pub fn expend(amount: u32, player: PlayerFilter) -> Self {
        Self::new(ExpendTrigger::new(player, amount))
    }

    /// Create a "whenever [player] win a clash" trigger.
    pub fn wins_clash(player: PlayerFilter) -> Self {
        Self::new(WinsClashTrigger::new(player))
    }

    pub fn wins_clash_with_surface(
        player: PlayerFilter,
        surface: ironsmith_core::ClashWinTriggerSurface,
    ) -> Self {
        Self::new(WinsClashTrigger::with_surface(player, surface))
    }

    // === Special Triggers ===

    /// Create an undying trigger.
    pub fn undying() -> Self {
        Self::new(KeywordAbilityTrigger::undying())
    }

    /// Create a persist trigger.
    pub fn persist() -> Self {
        Self::new(KeywordAbilityTrigger::persist())
    }

    /// Create a miracle trigger.
    ///
    /// Miracle triggers when this card is drawn as the first card of the turn.
    pub fn miracle() -> Self {
        Self::new(KeywordAbilityTrigger::miracle())
    }

    /// Create a custom trigger with a unique ID and description.
    pub fn custom(id: &'static str, description: String) -> Self {
        Self::new(CustomTrigger::new(id, description))
    }

    /// Create a state-trigger matcher. These are checked during SBA scans.
    pub fn state_based(description: impl Into<String>) -> Self {
        Self::new(StateTrigger::new(description.into()))
    }

    // === Trigger Combinators ===

    /// Create an "or" trigger that matches if any of the inner triggers match.
    ///
    /// This is useful for cards like Tivit which trigger on multiple conditions:
    /// "Whenever Tivit enters the battlefield or deals combat damage to a player"
    ///
    /// # Example
    ///
    /// ```ignore
    /// let trigger = Trigger::or(vec![
    ///     Trigger::this_enters_battlefield(),
    ///     Trigger::this_deals_combat_damage_to_player(PlayerFilter::Any),
    /// ]);
    /// ```
    pub fn or(triggers: Vec<Self>) -> Self {
        Self::new(OrTrigger::new(triggers))
    }

    /// Create an "or" trigger from exactly two triggers.
    ///
    /// Convenience method for the common case of combining two triggers.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let trigger = Trigger::either(
    ///     Trigger::this_enters_battlefield(),
    ///     Trigger::this_deals_combat_damage_to_player(PlayerFilter::Any),
    /// );
    /// ```
    pub fn either(a: Self, b: Self) -> Self {
        Self::new(OrTrigger::two(a, b))
    }
}

impl TriggerMatcher for Trigger {
    fn canonical_model(&self) -> Option<ironsmith_core::trigger_model::Trigger> {
        self.compiled_model().cloned()
    }

    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        self.matcher.matches(event, ctx)
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        self.matcher.subscribed_kinds()
    }

    fn display(&self) -> String {
        Trigger::display(self)
    }

    fn uses_snapshot(&self) -> bool {
        self.matcher.uses_snapshot()
    }

    fn looks_back_for_source(&self, event: &TriggerEvent) -> bool {
        self.matcher.looks_back_for_source(event)
    }

    fn trigger_count(&self, event: &TriggerEvent) -> u32 {
        self.matcher.trigger_count(event)
    }

    fn trigger_count_with_context(&self, event: &TriggerEvent, ctx: &TriggerContext) -> u32 {
        self.matcher.trigger_count_with_context(event, ctx)
    }

    fn event_value_amount(&self, event: &TriggerEvent, ctx: &TriggerContext) -> Option<i32> {
        self.matcher.event_value_amount(event, ctx)
    }

    fn mana_trigger_player(&self, event: &TriggerEvent, ctx: &TriggerContext) -> Option<PlayerId> {
        self.matcher.mana_trigger_player(event, ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_trigger_wrapper_this_enters_battlefield() {
        let trigger = Trigger::this_enters_battlefield();
        assert!(trigger.display().contains("enters"));
    }

    #[test]
    fn test_trigger_wrapper_dies() {
        let trigger = Trigger::dies(ObjectFilter::creature());
        assert!(trigger.display().contains("dies"));
        assert!(trigger.uses_snapshot());
    }

    #[test]
    fn test_trigger_wrapper_this_blocks_or_becomes_blocked() {
        let trigger = Trigger::this_blocks_or_becomes_blocked();
        assert!(trigger.display().contains("blocks"));
    }

    #[test]
    fn test_trigger_wrapper_clone() {
        let trigger = Trigger::this_enters_battlefield();
        let cloned = trigger.clone();
        assert_eq!(trigger.display(), cloned.display());
    }

    #[test]
    fn test_trigger_as_trait_object() {
        let trigger: Box<dyn TriggerMatcher> = Box::new(Trigger::this_enters_battlefield());
        assert!(trigger.display().contains("enters"));
    }
}

#[cfg(test)]
mod retained_trigger_model_tests {
    use super::*;

    #[test]
    fn retained_trigger_model_preserves_failed_access_and_invalidates_mutable_matcher() {
        let model = ironsmith_core::trigger_model::Trigger::this_enters_battlefield();
        let mut trigger = Trigger::from_model(model.clone()).expect("trigger model lowers");
        assert_eq!(trigger.compiled_model(), Some(&model));
        assert_eq!(
            format!("{trigger:?}"),
            format!("{:?}", Trigger::this_enters_battlefield())
        );
        let cloned = trigger.clone();
        assert!(
            trigger.downcast_mut::<ZoneChangeTrigger>().is_none(),
            "shared matcher cannot be mutated"
        );
        assert_eq!(
            trigger.compiled_model(),
            Some(&model),
            "failed access cannot lose retained data"
        );
        assert_eq!(cloned.compiled_model(), Some(&model));
        drop(cloned);
        assert!(
            trigger.downcast_mut::<ZoneChangeTrigger>().is_some(),
            "ordinary unique matcher mutation remains available"
        );
        assert!(
            trigger.compiled_model().is_none(),
            "mutable access invalidates the old model"
        );
    }

    #[test]
    fn retained_trigger_model_preserves_intro_mutation_and_clone_isolation() {
        let model = ironsmith_core::trigger_model::Trigger::this_enters_battlefield();
        let original = Trigger::from_model(model.clone()).expect("complete trigger model lowers");
        for (native, core) in [
            (
                TriggerIntroSurface::When,
                ironsmith_core::trigger_model::TriggerIntroSurface::When,
            ),
            (
                TriggerIntroSurface::Whenever,
                ironsmith_core::trigger_model::TriggerIntroSurface::Whenever,
            ),
            (
                TriggerIntroSurface::At,
                ironsmith_core::trigger_model::TriggerIntroSurface::At,
            ),
        ] {
            let changed = original.clone().with_intro_surface(native);
            let mut expected = model.clone();
            expected.intro_surface = Some(core);
            assert_eq!(changed.compiled_model(), Some(&expected));
            assert_eq!(changed.intro_surface(), Some(native));
            assert_eq!(original.compiled_model(), Some(&model));
            assert_eq!(original.intro_surface(), None);
        }
    }
}

#[cfg(test)]
mod native_random_trigger_model_contract_tests {
    use super::*;
    fn cases() -> Vec<(
        &'static str,
        Trigger,
        ironsmith_core::trigger_model::Trigger,
    )> {
        use ironsmith_core::trigger_model::Trigger as Model;
        let player = PlayerFilter::Specific(crate::PlayerId::from_index(1));
        vec![
            (
                "die",
                Trigger::player_rolls_die(player.clone()),
                Model::player_rolls_die(player.clone()),
            ),
            (
                "grouped",
                Trigger::player_rolls_die_with_surface(player.clone(), true),
                Model::player_rolls_die_with_surface(player.clone(), true),
            ),
            (
                "attractions",
                Trigger::player_rolls_to_visit_attractions(player.clone()),
                Model::player_rolls_to_visit_attractions(player.clone()),
            ),
            (
                "result",
                Trigger::player_rolls_result(player.clone(), 3),
                Model::player_rolls_result(player.clone(), 3),
            ),
            (
                "highest",
                Trigger::player_rolls_highest_natural_result(player.clone()),
                Model::player_rolls_highest_natural_result(player.clone()),
            ),
            (
                "win",
                Trigger::player_coin_flip_result(player.clone(), true),
                Model::player_coin_flip_result(player.clone(), true),
            ),
            (
                "lose",
                Trigger::player_coin_flip_result(player.clone(), false),
                Model::player_coin_flip_result(player.clone(), false),
            ),
            (
                "direct",
                Trigger::new(PlayerRollsDieTrigger::with_surface(player.clone(), true)),
                Model::player_rolls_die_with_surface(player.clone(), true),
            ),
            (
                "wrapped",
                Trigger::new(Trigger::player_rolls_die(player.clone())),
                Model::player_rolls_die(player),
            ),
        ]
    }
    #[test]
    fn native_random_trigger_models_retain_all_fields_and_matching_semantics() {
        let cases = cases();
        let missing = cases
            .iter()
            .filter(|(_, trigger, _)| trigger.compiled_model().is_none())
            .map(|(name, _, _)| *name)
            .collect::<Vec<_>>();
        assert!(
            missing.is_empty(),
            "native constructors lost canonical models: {missing:?}"
        );
        let game = crate::GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = crate::PlayerId::from_index(0);
        let bob = crate::PlayerId::from_index(1);
        let source = crate::ObjectId::from_raw(123);
        let context = TriggerContext::for_source(source, alice, &game);
        let events = [
            TriggerEvent::new_with_provenance(
                crate::events::other::DieRolledEvent::new(bob, source, 3, 6),
                Default::default(),
            ),
            TriggerEvent::new_with_provenance(
                crate::events::other::DieRolledEvent::new(bob, source, 6, 6),
                Default::default(),
            ),
            TriggerEvent::new_with_provenance(
                crate::events::other::DieRolledEvent::new(bob, source, 3, 6).for_attraction_visit(),
                Default::default(),
            ),
            TriggerEvent::new_with_provenance(
                crate::events::other::DieRolledEvent::new_planar(bob, source, 6),
                Default::default(),
            ),
            TriggerEvent::new_with_provenance(
                crate::events::other::DieRolledEvent::new(alice, source, 3, 6),
                Default::default(),
            ),
            TriggerEvent::new_with_provenance(
                crate::events::CoinFlippedEvent {
                    turn_ordinal: 0,
                    instruction_ordinal: 0,
                    player: bob,
                    source,
                    face: ironsmith_core::CoinFace::Heads,
                    call: Some(ironsmith_core::CoinFace::Heads),
                    winner: Some(bob),
                    loser: Some(alice),
                },
                Default::default(),
            ),
            TriggerEvent::new_with_provenance(
                crate::events::CoinFlippedEvent {
                    turn_ordinal: 0,
                    instruction_ordinal: 0,
                    player: bob,
                    source,
                    face: ironsmith_core::CoinFace::Heads,
                    call: Some(ironsmith_core::CoinFace::Tails),
                    winner: Some(alice),
                    loser: Some(bob),
                },
                Default::default(),
            ),
        ];
        for (name, native, expected) in cases {
            assert_eq!(native.compiled_model(), Some(&expected), "{name}");
            let wire = serde_json::to_string(native.compiled_model().unwrap()).unwrap();
            let model = serde_json::from_str(&wire).unwrap();
            let restored = Trigger::from_model(model).unwrap();
            assert_eq!(restored.display(), native.display(), "{name}");
            for event in &events {
                assert_eq!(
                    restored.matches(event, &context),
                    native.matches(event, &context),
                    "{name}: {event:?}"
                );
                assert_eq!(
                    restored.simultaneous_trigger_key(event),
                    native.simultaneous_trigger_key(event),
                    "{name}"
                );
            }
            let changed = native.clone().with_intro_surface(TriggerIntroSurface::When);
            let mut changed_expected = expected.clone();
            changed_expected.intro_surface =
                Some(ironsmith_core::trigger_model::TriggerIntroSurface::When);
            assert_eq!(changed.compiled_model(), Some(&changed_expected), "{name}");
            assert_eq!(
                native.compiled_model(),
                Some(&expected),
                "{name}: alias remains immutable"
            );
        }
    }
}

#[cfg(test)]
mod native_trigger_model_boundary_tests {
    use super::*;
    #[test]
    fn native_trigger_model_rejects_unrepresented_qualifiers_and_invalidates_mutation() {
        let player = PlayerFilter::You;
        let unsupported = Trigger::new(PlayerRollsDieTrigger {
            player: player.clone(),
            one_or_more: true,
            attraction_visit_only: true,
        });
        assert!(
            unsupported.compiled_model().is_none(),
            "never discard simultaneous grouping from an Attraction-only trigger"
        );
        let mut ordinary = Trigger::player_rolls_die(player.clone());
        assert!(ordinary.compiled_model().is_some());
        ordinary
            .downcast_mut::<PlayerRollsDieTrigger>()
            .unwrap()
            .one_or_more = true;
        assert!(
            ordinary.compiled_model().is_none(),
            "mutable matcher access invalidates prior canonical data"
        );
        let rebuilt = Trigger::new(
            ordinary
                .downcast_ref::<PlayerRollsDieTrigger>()
                .unwrap()
                .clone(),
        );
        assert_eq!(
            rebuilt.compiled_model(),
            Some(
                &ironsmith_core::trigger_model::Trigger::player_rolls_die_with_surface(
                    player, true
                )
            )
        );
    }
}
