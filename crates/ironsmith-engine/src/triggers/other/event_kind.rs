//! Generic event-kind triggers.

use crate::events::ControlChangedEvent;
use crate::events::EventKind;
use crate::triggers::TriggerEvent;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};

/// Trigger that only checks event kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventKindTrigger {
    pub kind: EventKind,
    pub display_text: String,
}

impl EventKindTrigger {
    pub fn new(kind: EventKind, display_text: impl Into<String>) -> Self {
        Self {
            kind,
            display_text: display_text.into(),
        }
    }
}

impl TriggerMatcher for EventKindTrigger {
    fn matches(&self, event: &TriggerEvent, _ctx: &TriggerContext) -> bool {
        event.kind() == self.kind
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![self.kind])
    }

    fn display(&self) -> String {
        self.display_text.clone()
    }

    fn looks_back_for_source(&self, event: &TriggerEvent) -> bool {
        event.kind() == self.kind
            && matches!(
                self.kind,
                EventKind::PermanentPhasedOut
                    | EventKind::ObjectBecameUnattached
                    | EventKind::ControlChanged
                    | EventKind::SpellCountered
                    | EventKind::PlayerLosesGame
            )
    }
}

/// Trigger that checks event kind and requires event object == source object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThisEventObjectTrigger {
    pub kind: EventKind,
    pub display_text: String,
}

impl ThisEventObjectTrigger {
    pub fn new(kind: EventKind, display_text: impl Into<String>) -> Self {
        Self {
            kind,
            display_text: display_text.into(),
        }
    }
}

impl TriggerMatcher for ThisEventObjectTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        event.kind() == self.kind && event.object_id() == Some(ctx.source_id)
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![self.kind])
    }

    fn display(&self) -> String {
        self.display_text.clone()
    }

    fn looks_back_for_source(&self, event: &TriggerEvent) -> bool {
        event.kind() == self.kind
            && matches!(
                self.kind,
                EventKind::PermanentPhasedOut
                    | EventKind::ObjectBecameUnattached
                    | EventKind::ControlChanged
                    | EventKind::SpellCountered
                    | EventKind::PlayerLosesGame
            )
    }
}

/// Trigger that fires when the controller of the ability source loses control of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceControllerLosesControlTrigger {
    pub source_description: String,
}

impl SourceControllerLosesControlTrigger {
    pub fn new(source_description: impl Into<String>) -> Self {
        Self {
            source_description: source_description.into(),
        }
    }
}

impl TriggerMatcher for SourceControllerLosesControlTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if let Some(event) = event.downcast::<ControlChangedEvent>() {
            return event.permanent == ctx.source_id
                && event.previous_controller == ctx.controller
                && event.new_controller != ctx.controller;
        }
        crate::triggers::ControlChangedTrigger {
            filter: crate::target::ObjectFilter::source(),
            change: ironsmith_core::trigger_model::ControlChangeDirection::Lost {
                player: crate::target::PlayerFilter::You,
            },
        }.matches(event, ctx)
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::When)
    }

    fn display(&self) -> String {
        format!("When you lose control of {}", self.source_description)
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::ControlChanged, EventKind::ZoneChange, EventKind::ObjectLeavesGame])
    }

    fn looks_back_for_source(&self, event: &TriggerEvent) -> bool {
        matches!(event.kind(), EventKind::ControlChanged | EventKind::ZoneChange | EventKind::ObjectLeavesGame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::other::{BecameMonstrousEvent, PlayersFinishedVotingEvent};
    use crate::game_state::GameState;
    use crate::ids::{ObjectId, PlayerId};
    use std::collections::HashMap;

    #[test]
    fn event_kind_trigger_matches_kind() {
        let game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);
        let trigger = EventKindTrigger::new(
            EventKind::PlayersFinishedVoting,
            "Whenever players finish voting",
        );
        let ctx = TriggerContext::for_source(source_id, alice, &game);
        let event = TriggerEvent::new_with_provenance(
            PlayersFinishedVotingEvent::new(
                source_id,
                alice,
                vec![],
                HashMap::new(),
                vec!["a".to_string(), "b".to_string()],
            ),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&event, &ctx));
    }

    #[test]
    fn this_event_object_trigger_matches_source_object() {
        let game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);
        let other_id = ObjectId::from_raw(2);
        let trigger = ThisEventObjectTrigger::new(
            EventKind::BecameMonstrous,
            "When this creature becomes monstrous",
        );
        let ctx = TriggerContext::for_source(source_id, alice, &game);
        let own_event = TriggerEvent::new_with_provenance(
            BecameMonstrousEvent::new(source_id, alice, 3),
            crate::provenance::ProvNodeId::default(),
        );
        let other_event = TriggerEvent::new_with_provenance(
            BecameMonstrousEvent::new(other_id, alice, 3),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&own_event, &ctx));
        assert!(!trigger.matches(&other_event, &ctx));
    }
}
