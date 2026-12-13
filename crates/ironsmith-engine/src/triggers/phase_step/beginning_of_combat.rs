//! "At the beginning of combat on [player]'s turn" trigger.

use crate::events::EventKind;
use crate::ids::PlayerId;
use crate::target::PlayerFilter;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};
use crate::triggers::{TriggerEvent, describe_player_filter_possessive};

/// Trigger that fires at the beginning of combat.
///
/// Used by cards like Hero of Bladehold, Aurelia, and many others.
#[derive(Debug, Clone, PartialEq)]
pub struct BeginningOfCombatTrigger {
    /// Which player's combat triggers this ability.
    pub player: PlayerFilter,
}

impl BeginningOfCombatTrigger {
    /// Create a new combat trigger for the specified player.
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    /// Create a combat trigger for your combat.
    pub fn your_combat() -> Self {
        Self::new(PlayerFilter::You)
    }

    /// Create a combat trigger for each player's combat.
    pub fn each_combat() -> Self {
        Self::new(PlayerFilter::Any)
    }
}

impl TriggerMatcher for BeginningOfCombatTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::BeginningOfCombat {
            return false;
        }
        let Some(player) = event.player() else {
            return false;
        };
        player_filter_matches(&self.player, player, ctx)
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::At)
    }

    fn display(&self) -> String {
        match &self.player {
            PlayerFilter::You => "At the beginning of combat on your turn".to_string(),
            PlayerFilter::Any => "At the beginning of each combat".to_string(),
            _ => format!(
                "At the beginning of combat on {} turn",
                describe_player_filter_possessive(&self.player)
            ),
        }
    }
}

/// A delayed rider on the exact combat phase created by its resolution.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BeginningOfAddedCombatTrigger {
    pub(crate) order: Option<u64>,
}

impl TriggerMatcher for BeginningOfAddedCombatTrigger {
    fn matches(&self, event: &TriggerEvent, _ctx: &TriggerContext) -> bool {
        let Some(order) = self.order else {
            return false;
        };
        event.downcast::<crate::events::BeginningOfCombatEvent>()
            .is_some_and(|event| event.added_combat_order == Some(order))
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::BeginningOfCombat])
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::At)
    }

    fn display(&self) -> String {
        "At the beginning of that combat".to_string()
    }
}

/// Which player's turn matches, shared with the end-step trigger so an
/// "enchanted player's" / "enchanted permanent's controller's" turn is
/// checked instead of matching every turn.
fn player_filter_matches(filter: &PlayerFilter, player: PlayerId, ctx: &TriggerContext) -> bool {
    super::beginning_of_end_step::player_filter_matches(filter, player, ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::phase::BeginningOfCombatEvent;
    use crate::game_state::GameState;
    use crate::ids::ObjectId;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn test_matches_own_combat() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);

        let trigger = BeginningOfCombatTrigger::your_combat();
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let event = TriggerEvent::new_with_provenance(
            BeginningOfCombatEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&event, &ctx));
    }

    #[test]
    fn test_display() {
        let trigger = BeginningOfCombatTrigger::your_combat();
        assert!(trigger.display().contains("combat"));
    }
}
