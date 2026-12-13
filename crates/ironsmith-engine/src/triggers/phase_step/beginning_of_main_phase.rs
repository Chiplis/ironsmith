//! "At the beginning of [player]'s main phase" trigger.

use crate::events::EventKind;
use crate::ids::PlayerId;
use crate::target::PlayerFilter;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};
use crate::triggers::{TriggerEvent, describe_player_filter_possessive};

/// Which main phase to trigger on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainPhaseType {
    /// Precombat main phase only.
    Precombat,
    /// Postcombat main phase only.
    Postcombat,
    /// Either main phase.
    Either,
}

/// Trigger that fires at the beginning of a player's main phase.
///
/// Can be configured to trigger on precombat, postcombat, or either main phase.
#[derive(Debug, Clone, PartialEq)]
pub struct BeginningOfMainPhaseTrigger {
    /// Which player's main phase triggers this ability.
    pub player: PlayerFilter,
    /// Which main phase(s) this triggers on.
    pub phase_type: MainPhaseType,
    /// Authored wording for triggers that subscribe to both main phases.
    pub main_phase_surface: ironsmith_core::trigger_model::MainPhaseSurface,
    /// Oracle presentation for postcombat-main triggers.
    pub postcombat_surface: ironsmith_core::trigger_model::PostcombatMainPhaseSurface,
}

impl BeginningOfMainPhaseTrigger {
    /// Create a new main phase trigger for the specified player and phase type.
    pub fn new(player: PlayerFilter, phase_type: MainPhaseType) -> Self {
        Self {
            player,
            phase_type,
            main_phase_surface: ironsmith_core::trigger_model::MainPhaseSurface::MainPhase,
            postcombat_surface:
                ironsmith_core::trigger_model::PostcombatMainPhaseSurface::SecondMain,
        }
    }

    pub fn new_with_main_phase_surface(
        player: PlayerFilter,
        surface: ironsmith_core::trigger_model::MainPhaseSurface,
    ) -> Self {
        Self {
            player,
            phase_type: MainPhaseType::Either,
            main_phase_surface: surface,
            postcombat_surface:
                ironsmith_core::trigger_model::PostcombatMainPhaseSurface::SecondMain,
        }
    }

    pub fn new_with_postcombat_surface(
        player: PlayerFilter,
        surface: ironsmith_core::trigger_model::PostcombatMainPhaseSurface,
    ) -> Self {
        Self {
            player,
            phase_type: MainPhaseType::Postcombat,
            main_phase_surface: ironsmith_core::trigger_model::MainPhaseSurface::MainPhase,
            postcombat_surface: surface,
        }
    }

    /// Create a precombat main phase trigger for your main phase.
    pub fn your_precombat_main_phase() -> Self {
        Self::new(PlayerFilter::You, MainPhaseType::Precombat)
    }

    /// Create a postcombat main phase trigger for your main phase.
    pub fn your_postcombat_main_phase() -> Self {
        Self::new(PlayerFilter::You, MainPhaseType::Postcombat)
    }

    /// Create a trigger for each precombat main phase.
    pub fn each_precombat_main_phase() -> Self {
        Self::new(PlayerFilter::Any, MainPhaseType::Precombat)
    }

    /// Create a trigger for each postcombat main phase.
    pub fn each_postcombat_main_phase() -> Self {
        Self::new(PlayerFilter::Any, MainPhaseType::Postcombat)
    }

    /// Create a trigger for each main phase (both precombat and postcombat).
    pub fn each_main_phase() -> Self {
        Self::new(PlayerFilter::Any, MainPhaseType::Either)
    }
}

impl TriggerMatcher for BeginningOfMainPhaseTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        let kind = event.kind();
        let is_precombat = kind == EventKind::BeginningOfPrecombatMainPhase;
        let is_postcombat = kind == EventKind::BeginningOfPostcombatMainPhase;

        if !is_precombat && !is_postcombat {
            return false;
        }

        // Check phase type restriction
        if is_precombat && self.phase_type == MainPhaseType::Postcombat {
            return false;
        }
        if is_postcombat && self.phase_type == MainPhaseType::Precombat {
            return false;
        }
        // CR 505.1b: "your second main phase" is only the turn's second main
        // phase, not an additional one created by Relentless Assault.
        if is_postcombat
            && self.phase_type == MainPhaseType::Postcombat
            && self.postcombat_surface
                == ironsmith_core::trigger_model::PostcombatMainPhaseSurface::SecondMain
            && event
                .downcast::<crate::events::phase::BeginningOfPostcombatMainPhaseEvent>()
                .and_then(|event| event.main_phase_ordinal)
                .is_some_and(|ordinal| ordinal != 2)
        {
            return false;
        }

        let Some(player) = event.player() else {
            return false;
        };
        player_filter_matches(&self.player, player, ctx)
    }

    fn display(&self) -> String {
        self.reading().text()
    }

    fn clause_reading(&self) -> Option<crate::triggers::TriggerClauseReading> {
        Some(self.reading())
    }
}

/// Which player's turn matches, shared with the end-step trigger so an
/// "enchanted player's" / "enchanted permanent's controller's" turn is
/// checked instead of matching every turn.
fn player_filter_matches(filter: &PlayerFilter, player: PlayerId, ctx: &TriggerContext) -> bool {
    super::beginning_of_end_step::player_filter_matches(filter, player, ctx)
}

impl BeginningOfMainPhaseTrigger {
    /// "At the beginning of <whose main phase>".
    fn reading(&self) -> crate::triggers::TriggerClauseReading {
        crate::triggers::TriggerClauseReading::at(
            crate::triggers::TriggerEventKind::BeginningOfStepOrPhase,
            format!("the beginning of {}", self.main_phase_phrase()),
        )
    }

    /// Whose main phase, and which: "your first main phase", "each of your
    /// postcombat main phases".
    pub fn main_phase_phrase(&self) -> String {
        if self.phase_type == MainPhaseType::Either
            && self.main_phase_surface
                == ironsmith_core::trigger_model::MainPhaseSurface::EachOfMainPhases
            && self.player == PlayerFilter::You
        {
            return "each of your main phases".to_string();
        }
        if self.phase_type == MainPhaseType::Postcombat {
            match (&self.player, self.postcombat_surface) {
                (
                    PlayerFilter::You,
                    ironsmith_core::trigger_model::PostcombatMainPhaseSurface::EachOfPostcombatMains,
                ) => {
                    return "each of your postcombat main phases".to_string();
                }
                (
                    PlayerFilter::You,
                    ironsmith_core::trigger_model::PostcombatMainPhaseSurface::PostcombatMain,
                ) => {
                    return "your postcombat main phase".to_string();
                }
                (
                    PlayerFilter::Any,
                    ironsmith_core::trigger_model::PostcombatMainPhaseSurface::PostcombatMain
                    | ironsmith_core::trigger_model::PostcombatMainPhaseSurface::EachOfPostcombatMains,
                ) => {
                    return "each postcombat main phase".to_string();
                }
                (
                    player,
                    ironsmith_core::trigger_model::PostcombatMainPhaseSurface::EachOfPostcombatMains,
                ) if !matches!(player, PlayerFilter::Opponent) => {
                    // "At the beginning of each of enchanted player's
                    // postcombat main phases" (Shadow of the Second Sun).
                    return format!(
                        "each of {} postcombat main phases",
                        describe_player_filter_possessive(player)
                    );
                }
                _ => {}
            }
        }
        let phase_str = match (&self.player, self.phase_type) {
            (PlayerFilter::Any, MainPhaseType::Precombat) => "player's first main phase",
            (PlayerFilter::Any, MainPhaseType::Postcombat) => "player's second main phase",
            (_, MainPhaseType::Precombat) => "first main phase",
            (_, MainPhaseType::Postcombat) => "second main phase",
            (_, MainPhaseType::Either) => "main phase",
        };
        match &self.player {
            PlayerFilter::You => format!("your {}", phase_str),
            PlayerFilter::Any => format!("each {}", phase_str),
            PlayerFilter::Opponent => format!("each opponent's {}", phase_str),
            _ => format!(
                "{} {}",
                describe_player_filter_possessive(&self.player),
                phase_str
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::phase::BeginningOfUpkeepEvent;
    use crate::events::phase::{
        BeginningOfPostcombatMainPhaseEvent, BeginningOfPrecombatMainPhaseEvent,
    };
    use crate::game_state::GameState;
    use crate::ids::ObjectId;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn test_display_precombat() {
        let trigger = BeginningOfMainPhaseTrigger::your_precombat_main_phase();
        assert!(trigger.display().contains("first main phase"));
    }

    #[test]
    fn test_display_postcombat() {
        let trigger = BeginningOfMainPhaseTrigger::your_postcombat_main_phase();
        assert!(trigger.display().contains("second main phase"));
    }

    #[test]
    fn typed_each_of_postcombat_surface_preserves_every_matching_phase() {
        let trigger = BeginningOfMainPhaseTrigger::new_with_postcombat_surface(
            PlayerFilter::You,
            ironsmith_core::trigger_model::PostcombatMainPhaseSurface::EachOfPostcombatMains,
        );
        assert_eq!(
            trigger.display(),
            "At the beginning of each of your postcombat main phases"
        );
    }

    #[test]
    fn test_matches_own_precombat_main_phase() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);

        let trigger = BeginningOfMainPhaseTrigger::your_precombat_main_phase();
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let event = TriggerEvent::new_with_provenance(
            BeginningOfPrecombatMainPhaseEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&event, &ctx));
    }

    #[test]
    fn test_matches_own_postcombat_main_phase() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);

        let trigger = BeginningOfMainPhaseTrigger::your_postcombat_main_phase();
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let event = TriggerEvent::new_with_provenance(
            BeginningOfPostcombatMainPhaseEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&event, &ctx));
    }

    #[test]
    fn test_precombat_does_not_match_postcombat() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);

        let trigger = BeginningOfMainPhaseTrigger::your_precombat_main_phase();
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let event = TriggerEvent::new_with_provenance(
            BeginningOfPostcombatMainPhaseEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&event, &ctx));
    }

    #[test]
    fn test_postcombat_does_not_match_precombat() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);

        let trigger = BeginningOfMainPhaseTrigger::your_postcombat_main_phase();
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let event = TriggerEvent::new_with_provenance(
            BeginningOfPrecombatMainPhaseEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&event, &ctx));
    }

    #[test]
    fn test_either_matches_both() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);

        let trigger = BeginningOfMainPhaseTrigger::new(PlayerFilter::You, MainPhaseType::Either);
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let precombat = TriggerEvent::new_with_provenance(
            BeginningOfPrecombatMainPhaseEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        let postcombat = TriggerEvent::new_with_provenance(
            BeginningOfPostcombatMainPhaseEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&precombat, &ctx));
        assert!(trigger.matches(&postcombat, &ctx));
    }

    #[test]
    fn each_of_your_main_phases_keeps_surface_and_matches_both_phases() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);
        let trigger = BeginningOfMainPhaseTrigger::new_with_main_phase_surface(
            PlayerFilter::You,
            ironsmith_core::trigger_model::MainPhaseSurface::EachOfMainPhases,
        );
        let ctx = TriggerContext::for_source(source_id, alice, &game);
        let precombat = TriggerEvent::new_with_provenance(
            BeginningOfPrecombatMainPhaseEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        let postcombat = TriggerEvent::new_with_provenance(
            BeginningOfPostcombatMainPhaseEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );

        assert_eq!(
            trigger.display(),
            "At the beginning of each of your main phases"
        );
        assert!(trigger.matches(&precombat, &ctx));
        assert!(trigger.matches(&postcombat, &ctx));
    }

    #[test]
    fn test_does_not_match_opponent_main_phase() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_id = ObjectId::from_raw(1);

        let trigger = BeginningOfMainPhaseTrigger::your_precombat_main_phase();
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let event = TriggerEvent::new_with_provenance(
            BeginningOfPrecombatMainPhaseEvent::new(bob),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&event, &ctx));
    }

    #[test]
    fn test_each_main_phase_matches_any_player() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_id = ObjectId::from_raw(1);

        let trigger = BeginningOfMainPhaseTrigger::each_precombat_main_phase();
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let alice_event = TriggerEvent::new_with_provenance(
            BeginningOfPrecombatMainPhaseEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        let bob_event = TriggerEvent::new_with_provenance(
            BeginningOfPrecombatMainPhaseEvent::new(bob),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&alice_event, &ctx));
        assert!(trigger.matches(&bob_event, &ctx));
    }

    #[test]
    fn test_does_not_match_unrelated_events() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);

        let trigger = BeginningOfMainPhaseTrigger::your_precombat_main_phase();
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let event = TriggerEvent::new_with_provenance(
            BeginningOfUpkeepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&event, &ctx));
    }
}
