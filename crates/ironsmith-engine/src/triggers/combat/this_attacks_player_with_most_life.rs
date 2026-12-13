//! "Whenever this creature attacks the player with the most life or tied for most life" trigger.

use crate::events::EventKind;
use crate::events::combat::{AttackEventTarget, CreatureAttackedEvent};
use crate::triggers::TriggerEvent;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};

/// Trigger that fires when the source creature attacks a player with the most life
/// (including ties).
#[derive(Debug, Clone, PartialEq)]
pub struct ThisAttacksPlayerWithMostLifeTrigger;

impl TriggerMatcher for ThisAttacksPlayerWithMostLifeTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::CreatureAttacked {
            return false;
        }
        let Some(e) = event.downcast::<CreatureAttackedEvent>() else {
            return false;
        };
        if e.attacker != ctx.source_id {
            return false;
        }

        let AttackEventTarget::Player(defending_player) = e.target else {
            return false;
        };

        ctx.matches_player(&crate::target::PlayerFilter::MostLifeTied, defending_player)
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::CreatureAttacked])
    }

    fn source_must_match_event_object(&self, event_kind: EventKind) -> bool {
        event_kind == EventKind::CreatureAttacked
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::Whenever)
    }

    fn display(&self) -> String {
        "Whenever this creature attacks the player with the most life or tied for most life"
            .to_string()
    }
}
