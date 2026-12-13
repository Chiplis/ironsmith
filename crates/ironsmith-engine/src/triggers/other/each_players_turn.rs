//! "At the beginning of each player's turn" trigger.

use crate::events::EventKind;
use crate::triggers::TriggerEvent;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};

#[derive(Debug, Clone, PartialEq)]
pub struct EachPlayersTurnTrigger;

impl TriggerMatcher for EachPlayersTurnTrigger {
    fn matches(&self, event: &TriggerEvent, _ctx: &TriggerContext) -> bool {
        // This triggers at the beginning of upkeep for any player
        event.kind() == EventKind::BeginningOfUpkeep
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::At)
    }

    fn display(&self) -> String {
        "At the beginning of each player's turn".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::BeginningOfUpkeepEvent;
    use crate::game_state::GameState;
    use crate::ids::{ObjectId, PlayerId};

    #[test]
    fn test_matches() {
        let game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_id = ObjectId::from_raw(1);

        let trigger = EachPlayersTurnTrigger;
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        assert!(trigger.matches(
            &TriggerEvent::new_with_provenance(
                BeginningOfUpkeepEvent::new(alice),
                crate::provenance::ProvNodeId::default()
            ),
            &ctx
        ));
        assert!(trigger.matches(
            &TriggerEvent::new_with_provenance(
                BeginningOfUpkeepEvent::new(bob),
                crate::provenance::ProvNodeId::default()
            ),
            &ctx
        ));
    }
}
