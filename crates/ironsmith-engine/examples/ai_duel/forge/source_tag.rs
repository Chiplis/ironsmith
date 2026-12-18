// SPDX-License-Identifier: GPL-3.0-or-later
//! Which part of the port made each decision. Use this to filter
//! teacher labels: drop or down-weight choices Forge itself did not make.
use ironsmith::PlayerId;

/// Who chose the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Origin {
    /// A ported Forge routine.
    Forge,
    /// IronSmith's generic default, used where the port has no answer.
    Fallback,
    /// A forced line replayed by a simulation trial.
    Trial,
    /// The training Agent's own guards replaced Forge's answer: loop and
    /// priority limits, payment retries, cancelled announcements.
    Harness,
}

/// One decision of the controller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecisionSource {
    pub player: PlayerId,
    pub turn: u32,
    /// The engine prompt: "priority", "targets", "blockers", ...
    pub decision: &'static str,
    pub origin: Origin,
    /// The port module that answered, such as "destroy", "pump_logic"
    /// or "land". The spell handler for scored priority actions.
    pub handler: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::{ForgeController, Profile};
    use ironsmith::{
        GameState, Zone,
        decision::{DecisionMaker, LegalAction},
        decisions::context::PriorityContext,
        game_state::Phase,
    };

    #[test]
    fn records_the_handler_of_each_priority_decision() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        g.turn.active_player = p;
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 3;
        g.turn.step = None;
        let mut ai = ForgeController::new(7);
        ai.set_seat(p, Profile::Default, &[]);
        let land = g.create_object_from_definition(&crate::deck(false)[0], p, Zone::Hand);
        let play = LegalAction::PlayLand { land_id: land };
        let menu = PriorityContext::new(&g, p, vec![play.clone(), LegalAction::PassPriority]);
        assert_eq!(ai.decide_priority(&g, &menu.unwrap()), play);
        let pass = PriorityContext::new(&g, p, vec![LegalAction::PassPriority]).unwrap();
        assert_eq!(ai.decide_priority(&g, &pass), LegalAction::PassPriority);
        let tags: Vec<_> = ai
            .take_decisions()
            .into_iter()
            .map(|t| (t.player, t.turn, t.decision, t.origin, t.handler))
            .collect();
        assert_eq!(
            tags,
            [
                (p, 3, "priority", Origin::Forge, "land"),
                (p, 3, "priority", Origin::Forge, "pass"),
            ]
        );
        assert!(ai.take_decisions().is_empty());
    }

    #[test]
    fn tags_every_decision_of_agent_forge_seats() {
        use crate::{Agent, Seat};
        let seed = 48;
        let decks = [crate::spell_deck(true), crate::spell_deck(false)];
        let mut agent = Agent::new([Seat::Forge(Profile::Default); 2], seed, false);
        agent.spells = true;
        let result = crate::duel::play(crate::deal(seed, &decks), &mut agent);
        assert!(result.is_ok(), "{result:?}");
        let tags = &agent.forge_decisions;
        assert!(tags.iter().any(|t| t.decision == "priority" && t.origin == Origin::Forge));
        assert!(tags.iter().any(|t| t.decision == "attackers"));
        assert!(tags.iter().all(|t| !t.handler.is_empty()), "{tags:?}");
        let mut counts = std::collections::BTreeMap::<_, usize>::new();
        for t in tags {
            *counts.entry((t.decision, t.origin, t.handler)).or_default() += 1;
        }
        eprintln!("{counts:#?}");
    }
}
