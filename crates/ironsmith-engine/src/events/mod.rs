//! Trait-based event system for replacement and prevention effects.
//!
//! This module provides a modular, trait-based approach to handling game events
//! that can be intercepted by replacement effects. Each event type implements
//! the `GameEventType` trait, and each replacement condition implements the
//! `ReplacementMatcher` trait.
//!
//! # Architecture
//!
//! The event system follows the same patterns as `EffectExecutor` and `TriggerMatcher`:
//!
//! - **Event types** (e.g., `DamageEvent`, `LifeGainEvent`) implement `GameEventType`
//! - **Matchers** (e.g., `DamageToPlayerMatcher`) implement `ReplacementMatcher`
//! - **Factory methods** on `Event` create instances easily
//!
//! # Example
//!
//! ```ignore
//! use ironsmith::events::{Event, EventContext};
//! use ironsmith::events::processing::process_trait_event;
//!
//! // Create a damage event using the factory method
//! let event = Event::damage(source_id, DamageTarget::Player(player), 3, false);
//!
//! // Process through the replacement effect system
//! let result = process_trait_event(&game, event);
//!
//! // Check the result
//! if result.is_prevented() {
//!     println!("Damage was prevented!");
//! }
//! ```
//!
//! # Creating Custom Matchers
//!
//! ```
//! use ironsmith::events::{ReplacementMatcher, GameEventType, EventKind, downcast_event, DamageEvent};
//! use ironsmith::events::context::PreparedEventContext;
//!
//! #[derive(Debug, Clone)]
//! struct MyDamageMatcher;
//!
//! impl ReplacementMatcher for MyDamageMatcher {
//!     fn matches_prepared_event(&self, event: &dyn GameEventType, _: &PreparedEventContext) -> bool {
//!         if event.event_kind() != EventKind::Damage {
//!             return false;
//!         }
//!         let Some(damage) = downcast_event::<DamageEvent>(event) else {
//!             return false;
//!         };
//!         damage.amount >= 5 // Only match damage of 5 or more
//!     }
//!
//!     fn display(&self) -> String {
//!         "When 5+ damage would be dealt".into()
//!     }
//! }
//!
//! assert_eq!(MyDamageMatcher.clone_box().display(), "When 5+ damage would be dealt");
//! ```

pub mod cause;
pub mod context;
pub mod processing;
pub mod traits;

// Event type modules
pub mod cards;
pub mod counters;
pub mod damage;
pub mod life;
pub mod mana;
pub mod permanents;
pub mod raw_event;
pub mod tokens;
pub mod zones;

// New event type modules for unified trigger system
pub mod combat;
pub mod other;
pub mod phase;
pub mod spells;

#[cfg(test)]
mod trigger_player_contract_tests;

// Re-export core types
pub use cause::{CauseFilter, CauseType, CauseTypeFilter, ControllerFilter, EventCause};
pub use context::EventContext;
pub use traits::{
    EventKind, GameEventType, RedirectValidTypes, RedirectableTarget, ReplacementMatcher,
    ReplacementPriority, downcast_event,
};

// Re-export event types
pub use cards::{DiscardEvent, DrawCauseAbility, DrawEvent};
pub use counters::{MoveCountersEvent, PutCountersEvent, RemoveCountersEvent, RemovePlayerCountersEvent};
pub(crate) use counters::CounterRemovalEvent;
pub use damage::{DamageEvent, DamagePreventedEvent, PreventedDamage};
pub use life::{LifeGainEvent, LifeLossEvent, LifePaidEvent};
pub use mana::{ManaAddedEvent, ManaLostEvent, ManaUnitSpentEvent};
pub use permanents::{DestroyEvent, SacrificeEvent, TapEvent, UntapEvent};
pub use tokens::CreateTokensEvent;
pub use zones::{EnterBattlefieldEvent, ZoneChangeEvent};

// Re-export new event types
pub use combat::{
    AttackEventTarget, CreatureAttackedAndUnblockedEvent, CreatureAttackedEvent,
    CreatureBecameBlockedEvent, CreatureBlockedEvent, PlayerAttackDeclarationEvent,
};
pub use other::{
    BecameMonstrousEvent, CardDiscardedEvent, CardRevealedEvent, CardsDrawnEvent, CoinFlippedEvent,
    CharacteristicGainedEvent, ControlChangedEvent, ConvertedEvent, CounterPlacedEvent, DayNightChangedEvent, GiftGivenEvent,
    NamedActionEvent, KeywordActionEvent, KeywordActionKind, LandPlayedEvent, MarkerChangeType, MarkersChangedEvent,
    CardMilledEvent, MutatedEvent, ObjectBecameAttachedEvent, ObjectBecameUnattachedEvent, PermanentPhasedInEvent, PermanentPhasedOutEvent, PermanentTappedEvent,
    PermanentUntappedEvent, PlayerLosesGameEvent, PlayerVote, PlayersFinishedVotingEvent,
    SearchLibraryEvent, ShuffleLibraryEvent, SpellCounteredEvent, StateTriggerEvent,
    TransformedEvent, TurnedFaceUpEvent, WouldKeywordActionMatcher,
};
pub use phase::{
    BeginningOfCleanupStepEvent, BeginningOfCombatEvent, BeginningOfDeclareAttackersStepEvent,
    BeginningOfDrawStepEvent,
    BeginningOfEndStepEvent, BeginningOfPostcombatMainPhaseEvent,
    BeginningOfPrecombatMainPhaseEvent, BeginningOfUpkeepEvent, EndOfCombatEvent,
    PermanentsUntapStepEvent,
};
pub use raw_event::RawEvent;
pub use spells::{
    AbilityActivatedEvent, AbilityTriggerZoneChangeCause, AbilityTriggeredEvent,
    BecomesTargetedEvent, SpellCastEvent, SpellCopiedEvent, SpellResolvedEvent,
};

// Re-export matchers
pub use cards::matchers::*;
pub use counters::matchers::*;
pub use damage::matchers::*;
pub use life::matchers::*;
pub use permanents::matchers::*;
pub use tokens::matchers::*;
pub use zones::matchers::*;

use crate::game_state::Target;
use crate::ids::{ObjectId, PlayerId};
use crate::object::CounterType;
use crate::provenance::ProvNodeId;
pub use crate::snapshot::ObjectSnapshot;
use crate::zone::Zone;

/// The target of damage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature="serialization",derive(serde::Serialize,serde::Deserialize))]
#[cfg_attr(feature="serialization",serde(deny_unknown_fields))]
pub enum DamageTarget {
    /// Damage to a player.
    Player(PlayerId),
    /// Damage to a creature or planeswalker.
    Object(ObjectId),
}

/// Wrapper around a boxed event type.
///
/// This provides a more ergonomic API for working with events and includes
/// factory methods for creating common event types.
#[derive(Debug, Clone)]
pub struct Event(pub RawEvent);

impl Event {
    /// Create an event from any type implementing GameEventType with explicit provenance.
    pub fn new_with_provenance<E: GameEventType + 'static>(
        event: E,
        provenance: ProvNodeId,
    ) -> Self {
        Self(RawEvent::new(event, provenance))
    }

    /// Create an event from a boxed payload with explicit provenance.
    pub fn from_boxed_with_provenance(
        event: Box<dyn GameEventType>,
        provenance: ProvNodeId,
    ) -> Self {
        Self(RawEvent::from_boxed(event, provenance))
    }

    /// Wrap an existing raw event envelope.
    pub fn from_raw(raw: RawEvent) -> Self {
        Self(raw)
    }

    /// Extract the raw event envelope.
    pub fn into_raw(self) -> RawEvent {
        self.0
    }

    /// Get the event kind for fast dispatch.
    pub fn kind(&self) -> EventKind {
        self.0.kind()
    }

    /// Get the inner event as a trait object.
    pub fn inner(&self) -> &dyn GameEventType {
        self.0.inner()
    }

    /// Get the provenance node for this event.
    pub fn provenance(&self) -> ProvNodeId {
        self.0.provenance()
    }

    /// Set provenance for this event.
    pub fn set_provenance(&mut self, provenance: ProvNodeId) {
        self.0.set_provenance(provenance);
    }

    /// Return this event with a different provenance node.
    pub fn with_provenance(mut self, provenance: ProvNodeId) -> Self {
        self.set_provenance(provenance);
        self
    }

    /// Re-wrap a new payload while preserving provenance.
    pub fn rewrap<E: GameEventType + 'static>(&self, event: E) -> Self {
        Self::new_with_provenance(event, self.provenance())
    }

    /// Re-wrap a boxed payload while preserving provenance.
    pub fn rewrap_boxed(&self, event: Box<dyn GameEventType>) -> Self {
        Self::from_boxed_with_provenance(event, self.provenance())
    }

    // Factory methods for common event types

    /// Create a damage event.
    pub fn damage(
        source: ObjectId,
        target: DamageTarget,
        amount: u32,
        is_combat: bool,
        cause: EventCause,
    ) -> Self {
        Self::new_with_provenance(
            DamageEvent::with_cause(source, target, amount, is_combat, cause),
            ProvNodeId::default(),
        )
    }

    /// Create an unpreventable damage event.
    pub fn unpreventable_damage(
        source: ObjectId,
        target: DamageTarget,
        amount: u32,
        is_combat: bool,
        cause: EventCause,
    ) -> Self {
        Self::new_with_provenance(
            DamageEvent::unpreventable_with_cause(source, target, amount, is_combat, cause),
            ProvNodeId::default(),
        )
    }

    /// Create a life gain event.
    pub fn life_gain(player: PlayerId, amount: u32) -> Self {
        Self::new_with_provenance(LifeGainEvent::new(player, amount), ProvNodeId::default())
    }

    /// Create a life loss event.
    pub fn life_loss(player: PlayerId, amount: u32, from_damage: bool) -> Self {
        Self::new_with_provenance(
            LifeLossEvent {
                player,
                amount,
                from_damage,
                from_radiation: false,
                from_payment: false,
                combat_total: None,
            },
            ProvNodeId::default(),
        )
    }

    /// Create a player-loses-game event.
    pub fn player_loses_game(player: PlayerId) -> Self {
        Self::new_with_provenance(PlayerLosesGameEvent::new(player), ProvNodeId::default())
    }

    /// Create a mana-added event.
    pub fn mana_added(
        source: ObjectId,
        controller: PlayerId,
        player: PlayerId,
        mana: Vec<crate::mana::ManaSymbol>,
    ) -> Self {
        Self::new_with_provenance(
            ManaAddedEvent::new(source, controller, player, mana),
            ProvNodeId::default(),
        )
    }

    /// Create a zone change event.
    pub fn zone_change(
        object: ObjectId,
        from: Zone,
        to: Zone,
        cause: EventCause,
        snapshot: Option<ObjectSnapshot>,
    ) -> Self {
        Self::new_with_provenance(
            ZoneChangeEvent::with_cause(object, from, to, cause, snapshot),
            ProvNodeId::default(),
        )
    }

    /// Create a zone change event with explicit destination objects.
    pub fn zone_change_with_results(
        object: ObjectId,
        result_objects: Vec<ObjectId>,
        from: Zone,
        to: Zone,
        cause: EventCause,
        snapshot: Option<ObjectSnapshot>,
    ) -> Self {
        Self::new_with_provenance(
            ZoneChangeEvent::with_results(object, result_objects, from, to, cause, snapshot),
            ProvNodeId::default(),
        )
    }

    /// Create an enter battlefield event.
    pub fn enter_battlefield(
        object: ObjectId,
        from: Zone,
        enters_tapped: bool,
        enters_with_counters: Vec<(CounterType, u32)>,
    ) -> Self {
        Self::new_with_provenance(
            EnterBattlefieldEvent {
                object,
            completed_snapshot: None,
                emerge_sacrifice: None,
                from: Some(from),
                creation: None,
                enters_tapped,
                enters_attacking: false,
                enters_face_down:false,
                enters_with_counters,
                counter_placers: Vec::new(),
                linked_exile_with_entering: Vec::new(),
                enters_as_copy_of: None,
                copy_followups: Vec::new(),
                copy_duration: None,
                copy_name_override: None,
                added_colors: crate::color::ColorSet::new(),
                added_card_types: Vec::new(),
                removes_other_card_types: false,
                added_supertypes: Vec::new(),
                removed_supertypes: Vec::new(),
                added_subtypes: Vec::new(),
                entry_granted_subtypes: Vec::new(),
                added_abilities: Vec::new(),
                set_base_power_toughness: None,
                controller_override: None,
                prepared_choices: None,
                pending_program: None,
                program_choices: Default::default(),
                prior_copy_exceptions: None,
            },
            ProvNodeId::default(),
        )
    }

    /// Create a "dies" zone change event (battlefield -> graveyard).
    pub fn dies(object_id: ObjectId, controller: PlayerId, snapshot: ObjectSnapshot) -> Self {
        let cause = EventCause::from_sba();
        let _ = controller;
        Self::new_with_provenance(
            ZoneChangeEvent::with_cause(
                object_id,
                Zone::Battlefield,
                Zone::Graveyard,
                cause,
                Some(snapshot),
            ),
            ProvNodeId::default(),
        )
    }

    /// Create a put counters event.
    pub fn put_counters(
        target: ObjectId,
        counter_type: CounterType,
        count: u32,
        cause: EventCause,
    ) -> Self {
        Self::new_with_provenance(
            PutCountersEvent::with_cause(Target::Object(target), counter_type, count, cause),
            ProvNodeId::default(),
        )
    }

    /// Create a player counter event.
    pub fn put_player_counters(
        target: PlayerId,
        counter_type: CounterType,
        count: u32,
        cause: EventCause,
    ) -> Self {
        Self::new_with_provenance(
            PutCountersEvent::with_cause(Target::Player(target), counter_type, count, cause),
            ProvNodeId::default(),
        )
    }

    /// Create a token creation event.
    pub fn create_tokens(controller: PlayerId, count: u32, cause: EventCause) -> Self {
        Self::new_with_provenance(
            CreateTokensEvent::with_cause(controller, count, cause),
            ProvNodeId::default(),
        )
    }

    /// Create a token creation event with known token characteristics.
    pub fn create_tokens_with_token(
        controller: PlayerId,
        count: u32,
        token: crate::object::Object,
        cause: EventCause,
    ) -> Self {
        Self::new_with_provenance(
            CreateTokensEvent::with_token_cause(controller, count, token, cause),
            ProvNodeId::default(),
        )
    }

    /// Create a remove counters event.
    pub fn remove_counters(target: ObjectId, counter_type: CounterType, count: u32) -> Self {
        Self::new_with_provenance(
            RemoveCountersEvent::new(target, counter_type, count),
            ProvNodeId::default(),
        )
    }

    /// Create a move counters event.
    pub fn move_counters(
        from: ObjectId,
        to: ObjectId,
        counter_type: Option<CounterType>,
        count: Option<u32>,
    ) -> Self {
        Self::new_with_provenance(
            MoveCountersEvent {
                from,
                to,
                counter_type,
                count,
            },
            ProvNodeId::default(),
        )
    }

    /// Create a draw event.
    pub fn draw(player: PlayerId, count: u32, is_first_this_turn: bool) -> Self {
        Self::new_with_provenance(
            DrawEvent::new(player, count, is_first_this_turn),
            ProvNodeId::default(),
        )
    }

    /// Create a draw event for one card of a multi-card draw instruction.
    pub fn draw_in_instruction(
        player: PlayerId,
        count: u32,
        is_first_this_turn: bool,
        first_of_instruction: bool,
        first_of_draw_step: bool,
    ) -> Self {
        Self::draw_in_instruction_with_cause(
            player,
            count,
            is_first_this_turn,
            first_of_instruction,
            first_of_draw_step,
            None,
        )
    }

    /// As [`Self::draw_in_instruction`], recording the activated ability whose
    /// resolving instruction proposed the draw.
    pub fn draw_in_instruction_with_cause(
        player: PlayerId,
        count: u32,
        is_first_this_turn: bool,
        first_of_instruction: bool,
        first_of_draw_step: bool,
        cause_ability: Option<DrawCauseAbility>,
    ) -> Self {
        Self::new_with_provenance(
            DrawEvent::new(player, count, is_first_this_turn)
                .with_first_of_instruction(first_of_instruction)
                .with_first_of_draw_step(first_of_draw_step)
                .with_cause_ability(cause_ability),
            ProvNodeId::default(),
        )
    }

    /// Create a discard event with a custom cause.
    pub fn discard_with_cause(card: ObjectId, player: PlayerId, cause: EventCause) -> Self {
        Self::new_with_provenance(
            DiscardEvent::with_cause(card, player, cause),
            ProvNodeId::default(),
        )
    }

    /// Create a tap event.
    pub fn tap(permanent: ObjectId) -> Self {
        Self::new_with_provenance(TapEvent { permanent }, ProvNodeId::default())
    }

    /// Create an untap event.
    pub fn untap(permanent: ObjectId) -> Self {
        Self::new_with_provenance(UntapEvent { permanent }, ProvNodeId::default())
    }

    /// Create a destroy event.
    pub fn destroy(permanent: ObjectId, source: Option<ObjectId>) -> Self {
        Self::new_with_provenance(DestroyEvent::new(permanent, source), ProvNodeId::default())
    }

    /// Create a sacrifice event.
    pub fn sacrifice(permanent: ObjectId, source: Option<ObjectId>) -> Self {
        Self::new_with_provenance(
            SacrificeEvent::new(permanent, source),
            ProvNodeId::default(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_event_factory_damage() {
        let source = ObjectId::from_raw(1);
        let target = DamageTarget::Player(PlayerId::from_index(0));
        let event = Event::damage(source, target, 3, false, EventCause::effect());

        assert_eq!(event.kind(), EventKind::Damage);
    }

    #[test]
    fn test_event_factory_life_gain() {
        let event = Event::life_gain(PlayerId::from_index(0), 5);
        assert_eq!(event.kind(), EventKind::LifeGain);
    }

    #[test]
    fn test_event_factory_zone_change() {
        let event = Event::zone_change(
            ObjectId::from_raw(1),
            Zone::Hand,
            Zone::Battlefield,
            EventCause::effect(),
            None,
        );
        assert_eq!(event.kind(), EventKind::ZoneChange);
    }

    #[test]
    fn test_event_clone() {
        let event = Event::life_gain(PlayerId::from_index(0), 5);
        let cloned = event.clone();
        assert_eq!(event.kind(), cloned.kind());
    }
}

pub use other::MonarchChangedEvent;

pub use other::{CopyCardSourceEvent,CopySourceOperation,WouldSelectCopySourceMatcher};
pub use other::{CreateCardsEvent, WouldCreateCardsMatcher};
