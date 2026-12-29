//! "Whenever this creature deals combat damage to a player" trigger.

use crate::events::DamageEvent;
use crate::events::DamageTarget;
use crate::events::EventKind;
use crate::filter::player_filter_matches_game;
use crate::target::{PlayerFilter, SourceReferenceSurface};
use crate::triggers::TriggerEvent;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};

#[derive(Debug, Clone, PartialEq)]
pub struct ThisDealsCombatDamageToPlayerTrigger {
    pub player: PlayerFilter,
    pub source_surface: Option<SourceReferenceSurface>,
}

impl ThisDealsCombatDamageToPlayerTrigger {
    pub fn new(player: PlayerFilter) -> Self {
        Self {
            player,
            source_surface: None,
        }
    }

    pub fn with_source_surface(
        player: PlayerFilter,
        source_surface: SourceReferenceSurface,
    ) -> Self {
        Self {
            player,
            source_surface: Some(source_surface),
        }
    }
}

impl TriggerMatcher for ThisDealsCombatDamageToPlayerTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::Damage {
            return false;
        }
        let Some(e) = event.downcast::<DamageEvent>() else {
            return false;
        };
        let DamageTarget::Player(damaged_player) = e.target else {
            return false;
        };
        // Must be combat damage to a matching player from the source.
        // Prevented damage is never dealt (CR 615.1).
        e.is_combat
            && e.amount > 0
            && e.source == ctx.source_id
            && player_filter_matches_game(&self.player, damaged_player, ctx.game, &ctx.filter_ctx)
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::Damage])
    }

    fn display(&self) -> String {
        self.reading().text()
    }

    fn clause_reading(&self) -> Option<crate::triggers::TriggerClauseReading> {
        Some(self.reading())
    }

    fn event_value_amount(&self, event: &TriggerEvent, ctx: &TriggerContext) -> Option<i32> {
        let e = event.downcast::<DamageEvent>()?;
        let DamageTarget::Player(damaged_player) = e.target else {
            return None;
        };
        (e.is_combat
            && e.source == ctx.source_id
            && player_filter_matches_game(&self.player, damaged_player, ctx.game, &ctx.filter_ctx))
        .then_some(i32::try_from(e.amount).unwrap_or(i32::MAX))
    }
}

impl ThisDealsCombatDamageToPlayerTrigger {
    /// "Whenever <this creature> deals combat damage to <player>".
    fn reading(&self) -> crate::triggers::TriggerClauseReading {
        let source = self
            .source_surface
            .as_ref()
            .map(SourceReferenceSurface::display_text)
            .unwrap_or_else(|| "this creature".to_string());
        let player = match &self.player {
            PlayerFilter::Any => "a player".to_string(),
            PlayerFilter::Opponent => "an opponent".to_string(),
            _ => self.player.description(),
        };
        crate::triggers::TriggerClauseReading::whenever(crate::triggers::TriggerEventKind::DealsCombatDamage, source, "deals combat damage to")
            .with_object(player)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_state::GameState;
    use crate::ids::{ObjectId, PlayerId};

    #[test]
    fn test_matches_combat_damage_to_player() {
        let game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_id = ObjectId::from_raw(1);

        let trigger = ThisDealsCombatDamageToPlayerTrigger::new(PlayerFilter::Any);
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let event = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                source_id,
                DamageTarget::Player(bob),
                3,
                true, // is_combat
                crate::events::cause::EventCause::combat_damage(source_id),
            ),
            crate::provenance::ProvNodeId::default(),
        );

        assert!(trigger.matches(&event, &ctx));
    }

    #[test]
    fn test_does_not_match_non_combat_damage() {
        let game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_id = ObjectId::from_raw(1);

        let trigger = ThisDealsCombatDamageToPlayerTrigger::new(PlayerFilter::Any);
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let event = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                source_id,
                DamageTarget::Player(bob),
                3,
                false, // is_combat = false
                crate::events::cause::EventCause::effect(),
            ),
            crate::provenance::ProvNodeId::default(),
        );

        assert!(!trigger.matches(&event, &ctx));
        assert_eq!(trigger.event_value_amount(&event, &ctx), None);
    }

    #[test]
    fn test_event_value_amount_uses_combat_damage_amount() {
        let game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_id = ObjectId::from_raw(1);

        let trigger = ThisDealsCombatDamageToPlayerTrigger::new(PlayerFilter::Any);
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let event = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                source_id,
                DamageTarget::Player(bob),
                5,
                true,
                crate::events::cause::EventCause::combat_damage(source_id),
            ),
            crate::provenance::ProvNodeId::default(),
        );

        assert_eq!(trigger.event_value_amount(&event, &ctx), Some(5));
    }

    #[test]
    fn test_matches_respects_opponent_filter() {
        let game = GameState::new(
            vec![
                "Alice".to_string(),
                "Bob".to_string(),
                "Charlie".to_string(),
            ],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_id = ObjectId::from_raw(1);

        let trigger = ThisDealsCombatDamageToPlayerTrigger::new(PlayerFilter::Opponent);
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let hits_controller = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                source_id,
                DamageTarget::Player(alice),
                5,
                true,
                crate::events::cause::EventCause::combat_damage(source_id),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&hits_controller, &ctx));
        assert_eq!(trigger.event_value_amount(&hits_controller, &ctx), None);

        let hits_opponent = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                source_id,
                DamageTarget::Player(bob),
                5,
                true,
                crate::events::cause::EventCause::combat_damage(source_id),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&hits_opponent, &ctx));
        assert_eq!(trigger.event_value_amount(&hits_opponent, &ctx), Some(5));
    }

    #[test]
    fn display_preserves_named_source_surface() {
        let trigger = ThisDealsCombatDamageToPlayerTrigger::with_source_surface(
            PlayerFilter::Any,
            SourceReferenceSurface::ShortName("Ragavan".to_string()),
        );

        assert_eq!(
            trigger.display(),
            "Whenever Ragavan deals combat damage to a player"
        );
    }
}
