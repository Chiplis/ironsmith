//! "Whenever [player] rolls a die" trigger.

use crate::events::EventKind;
use crate::events::other::DieRolledEvent;
use crate::target::PlayerFilter;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};
use crate::triggers::TriggerEvent;

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerRollsPlanarDieTrigger(pub PlayerFilter);

impl TriggerMatcher for PlayerRollsPlanarDieTrigger {
    fn canonical_model(&self) -> Option<ironsmith_core::trigger_model::Trigger> {
        Some(ironsmith_core::trigger_model::Trigger::player_rolls_planar_die(self.0.clone()))
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::DieRolled])
    }

    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        event.downcast::<DieRolledEvent>().is_some_and(|roll| {
            roll.is_planar && ctx.matches_player(&self.0, roll.player)
        })
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::Whenever)
    }

    fn display(&self) -> String {
        let verb = if self.0 == PlayerFilter::You { "roll" } else { "rolls" };
        format!("Whenever {} {verb} the planar die", self.0.description())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerRollsDieTrigger {
    pub player: PlayerFilter,
    /// Oracle groups a single roll event as "one or more dice" even when the
    /// event contains multiple physical dice.
    pub one_or_more: bool,
    pub attraction_visit_only: bool,
}

impl PlayerRollsDieTrigger {
    pub fn for_attraction_visit(player: PlayerFilter) -> Self {
        Self {
            player,
            one_or_more: false,
            attraction_visit_only: true,
        }
    }

    pub fn new(player: PlayerFilter) -> Self {
        Self::with_surface(player, false)
    }

    pub fn with_surface(player: PlayerFilter, one_or_more: bool) -> Self {
        Self {
            player,
            one_or_more,
            attraction_visit_only: false,
        }
    }
}

impl TriggerMatcher for PlayerRollsDieTrigger {
    fn canonical_model(&self) -> Option<ironsmith_core::trigger_model::Trigger> {
        let Self { player, one_or_more, attraction_visit_only } = self;
        if *attraction_visit_only {
            if *one_or_more { return None; }
            Some(ironsmith_core::trigger_model::Trigger::player_rolls_to_visit_attractions(player.clone()))
        } else {
            Some(ironsmith_core::trigger_model::Trigger::player_rolls_die_with_surface(player.clone(), *one_or_more))
        }
    }

    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::DieRolled {
            return false;
        }
        let Some(e) = event.downcast::<DieRolledEvent>() else {
            return false;
        };

        if self.attraction_visit_only && (!e.is_attraction_visit || e.is_planar) {
            return false;
        }
        ctx.matches_player(&self.player, e.player)
    }

    fn simultaneous_trigger_key(
        &self,
        event: &TriggerEvent,
    ) -> Option<crate::triggers::matcher_trait::SimultaneousTriggerKey> {
        // Every die one instruction rolls is one "one or more dice" event.
        self.one_or_more.then(||event.downcast::<DieRolledEvent>()).flatten()
            .map(|roll|crate::triggers::matcher_trait::SimultaneousTriggerKey::PlayerDieRollBatch(roll.player))
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::Whenever)
    }

    fn display(&self) -> String {
        if self.attraction_visit_only {
            return match &self.player {
                PlayerFilter::You => "Whenever you roll to visit your Attractions".to_string(),
                PlayerFilter::Opponent => {
                    "Whenever an opponent rolls to visit their Attractions".to_string()
                }
                PlayerFilter::Active => {
                    "Whenever the active player rolls to visit their Attractions".to_string()
                }
                PlayerFilter::Specific(_) => {
                    "Whenever that player rolls to visit their Attractions".to_string()
                }
                _ => "Whenever a player rolls to visit their Attractions".to_string(),
            };
        }
        if self.one_or_more {
            return match &self.player {
                PlayerFilter::You => "Whenever you roll one or more dice".to_string(),
                PlayerFilter::Opponent => "Whenever an opponent rolls one or more dice".to_string(),
                PlayerFilter::Any => "Whenever a player rolls one or more dice".to_string(),
                PlayerFilter::Active => {
                    "Whenever the active player rolls one or more dice".to_string()
                }
                PlayerFilter::Specific(_) => {
                    "Whenever that player rolls one or more dice".to_string()
                }
                _ => "Whenever a player rolls one or more dice".to_string(),
            };
        }
        match &self.player {
            PlayerFilter::You => "Whenever you roll a die".to_string(),
            PlayerFilter::Opponent => "Whenever an opponent rolls a die".to_string(),
            PlayerFilter::Any => "Whenever a player rolls a die".to_string(),
            PlayerFilter::Active => "Whenever the active player rolls a die".to_string(),
            PlayerFilter::Specific(_) => "Whenever that player rolls a die".to_string(),
            _ => "Whenever a player rolls a die".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_roll_surface_is_preserved() {
        assert_eq!(
            PlayerRollsDieTrigger::with_surface(PlayerFilter::You, true).display(),
            "Whenever you roll one or more dice"
        );
        assert_eq!(
            PlayerRollsDieTrigger::new(PlayerFilter::You).display(),
            "Whenever you roll a die"
        );
    }
}

#[cfg(test)]
mod attraction_roll_tests {
    use super::*;
    use crate::{
        GameState,
        ids::{ObjectId, PlayerId},
    };

    #[test]
    fn attraction_roll_trigger_distinguishes_purpose_and_player() {
        let game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = ObjectId::from_raw(123);
        let ctx = TriggerContext::for_source(source, alice, &game);
        let visit = PlayerRollsDieTrigger::for_attraction_visit(PlayerFilter::You);
        let ordinary = PlayerRollsDieTrigger::new(PlayerFilter::You);
        for result in [1, 5, 6] {
            let event = TriggerEvent::new_with_provenance(
                DieRolledEvent::new(alice, source, result, 6).for_attraction_visit(),
                Default::default(),
            );
            assert!(visit.matches(&event, &ctx));
            assert!(ordinary.matches(&event, &ctx));
            let ordinary_event = TriggerEvent::new_with_provenance(
                DieRolledEvent::new(alice, source, result, 6),
                Default::default(),
            );
            assert!(!visit.matches(&ordinary_event, &ctx));
        }
        let other_player = TriggerEvent::new_with_provenance(
            DieRolledEvent::new(bob, source, 6, 6).for_attraction_visit(),
            Default::default(),
        );
        assert!(!visit.matches(&other_player, &ctx));
        let planar = TriggerEvent::new_with_provenance(
            DieRolledEvent::new_planar(alice, source, 6),
            Default::default(),
        );
        assert!(!visit.matches(&planar, &ctx));
    }
}
