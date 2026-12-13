//! Vote effect implementation for council's dilemma and similar mechanics.

use std::collections::HashMap;

use crate::effect::{Effect, EffectOutcome};
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::ids::ObjectId;
use crate::ids::PlayerId;
use crate::target::ChooseSpec;
use crate::target::PlayerFilter;

pub type VoteOption = ironsmith_core::VoteOption<Effect>;

/// Stores the resolved outcome of a vote for later conditions and follow-up effects.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VoteResult {
    pub option_counts: HashMap<String, usize>,
    pub object_counts: HashMap<ObjectId, usize>,
    pub player_counts: HashMap<PlayerId, usize>,
    pub total_votes: usize,
}

impl VoteResult {
    pub fn count_for_option(&self, option: &str) -> usize {
        self.option_counts
            .iter()
            .find_map(|(name, count)| name.eq_ignore_ascii_case(option).then_some(*count))
            .unwrap_or(0)
    }

    pub fn count_for_player_filter(&self, filter: &PlayerFilter) -> usize {
        match filter {
            PlayerFilter::Specific(player) => self.player_counts.get(player).copied().unwrap_or(0),
            _ => 0,
        }
    }

    pub fn option_gets_more_votes(&self, option: &str) -> bool {
        let current = self.count_for_option(option);
        current > 0
            && self
                .option_counts
                .iter()
                .filter(|(name, _)| !name.eq_ignore_ascii_case(option))
                .all(|(_, count)| current > *count)
    }

    pub fn option_gets_more_votes_or_tied(&self, option: &str) -> bool {
        let current = self.count_for_option(option);
        current > 0
            && self
                .option_counts
                .iter()
                .filter(|(name, _)| !name.eq_ignore_ascii_case(option))
                .all(|(_, count)| current >= *count)
    }
}

pub const VOTE_WINNERS_TAG: &str = "__vote_winners__";
pub const VOTED_OBJECTS_TAG: &str = "__voted_objects__";

pub type VoteChoice = ironsmith_core::VoteChoice<Effect>;

/// Effect that implements council's dilemma and similar voting mechanics.
///
/// Each player votes for one of the options. The controller can get extra votes.
/// After all votes are cast, effects are executed based on vote counts.
///
/// # Example
///
/// ```ignore
/// // Tivit's council's dilemma
/// let vote = VoteEffect::new(
///     vec![
///         VoteOption::new("evidence", vec![Effect::investigate()]),
///         VoteOption::new("bribery", vec![Effect::create_tokens(treasure_token(), 1)]),
///     ],
///     1, // Controller gets 1 extra vote
/// );
/// ```
pub type VoteEffect = ironsmith_core::VoteEffect<Effect>;

/// Ordered payloads replace legacy option-local bodies. Metadata must follow
/// the program actually executed, so unused legacy targets are not selected.
fn vote_child_effect_groups(vote: &VoteEffect) -> Vec<&[Effect]> {
    if !vote.payloads.is_empty() {
        return vote
            .payloads
            .iter()
            .map(|payload| payload.effects())
            .collect();
    }
    match &vote.choice {
        VoteChoice::NamedOptions(options) => options
            .iter()
            .map(|option| option.effects_per_vote.as_slice())
            .collect(),
        _ => Vec::new(),
    }
}

crate::effect_defaults!(VoteEffect => VoteEffect;
    CostCapability, PreparedActionCapability, ManaProductionCapability
);

impl crate::effects::EffectStructure for VoteEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        for group in vote_child_effect_groups(self) {
            for effect in group {
                visitor(effect);
            }
        }
    }
}

impl crate::effects::TargetingCapability for VoteEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        let groups = vote_child_effect_groups(self);
        super::target_metadata::first_target_spec(&groups)
    }

    fn decision_related_object_specs(&self) -> Vec<ChooseSpec> {
        let groups = vote_child_effect_groups(self);
        super::target_metadata::related_object_specs(&groups)
    }

    fn target_description(&self) -> &'static str {
        let groups = vote_child_effect_groups(self);
        super::target_metadata::first_target_description(&groups, "target")
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        let groups = vote_child_effect_groups(self);
        super::target_metadata::first_target_count(&groups)
    }
}

impl crate::effects::EffectForecast for VoteEffect {
    fn forecast_children(&self) -> crate::effects::ForecastChildren {
        crate::effects::ForecastChildren::Chosen
    }
}

impl EffectExecutor for VoteEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        super::vote_runtime::run_vote(self, game, ctx)
    }

    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        super::vote_runtime::run_vote_with_outputs(self, game, ctx)
    }
}

#[cfg(test)]
mod tests {
    use crate::effects::TargetingCapability as _;
    use super::*;
    use crate::decision::AutoPassDecisionMaker;
    use crate::decision::DecisionMaker;
    use crate::ids::PlayerId;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn setup_multiplayer_game() -> GameState {
        GameState::new(
            vec![
                "Alice".to_string(),
                "Bob".to_string(),
                "Charlie".to_string(),
            ],
            20,
        )
    }

    struct AcceptExtraVoteDecisionMaker;
    impl DecisionMaker for AcceptExtraVoteDecisionMaker {
        fn decide_boolean(
            &mut self,
            _game: &GameState,
            _ctx: &crate::decisions::context::BooleanContext,
        ) -> bool {
            true
        }
    }

    #[test]
    fn test_vote_effect_basic() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        // Simple vote: gain life options
        let vote = VoteEffect::basic(vec![
            VoteOption::new("option_a", vec![Effect::gain_life(1)]),
            VoteOption::new("option_b", vec![Effect::gain_life(2)]),
        ]);

        let initial_life = game.player(alice).unwrap().life;

        // With AutoPassDecisionMaker, players vote for first option
        let mut dm = AutoPassDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        vote.execute(&mut game, &mut ctx).unwrap();

        // Both players voted for option_a (gain 1 life), so 2 votes = 2 life gained
        assert_eq!(game.player(alice).unwrap().life, initial_life + 2);
    }

    #[test]
    fn test_vote_effect_with_extra_votes() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        // Council's dilemma: controller gets 1 extra vote
        let vote = VoteEffect::councils_dilemma(vec![
            VoteOption::new("option_a", vec![Effect::gain_life(1)]),
            VoteOption::new("option_b", vec![Effect::gain_life(2)]),
        ]);

        let initial_life = game.player(alice).unwrap().life;

        let mut dm = AcceptExtraVoteDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        vote.execute(&mut game, &mut ctx).unwrap();

        // Alice votes twice (1 + 1 optional extra), Bob votes once
        // All vote for first option = 3 votes for option_a
        // 3 votes * 1 life = 3 life gained
        assert_eq!(game.player(alice).unwrap().life, initial_life + 3);
    }

    #[test]
    fn test_vote_effect_multiplayer() {
        let mut game = setup_multiplayer_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        // Basic vote with 3 players
        let vote = VoteEffect::basic(vec![
            VoteOption::new("option_a", vec![Effect::gain_life(1)]),
            VoteOption::new("option_b", vec![Effect::gain_life(2)]),
        ]);

        let initial_life = game.player(alice).unwrap().life;

        let mut dm = AutoPassDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        vote.execute(&mut game, &mut ctx).unwrap();

        // 3 players, each votes once for option_a = 3 life gained
        assert_eq!(game.player(alice).unwrap().life, initial_life + 3);
    }

    #[test]
    fn test_vote_effect_empty_options() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        let vote = VoteEffect::basic(vec![]);

        let mut dm = AutoPassDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        let result = vote.execute(&mut game, &mut ctx).unwrap();
        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
    }

    #[test]
    fn test_vote_effect_clone_box() {
        let vote = VoteEffect::councils_dilemma(vec![VoteOption::new(
            "option_a",
            vec![Effect::gain_life(1)],
        )]);
        let cloned = vote.clone_box();
        assert!(format!("{:?}", cloned).contains("VoteEffect"));
    }

    #[test]
    fn vote_effect_forwards_nested_target_metadata() {
        let vote = VoteEffect::basic(vec![
            VoteOption::new("counter", vec![Effect::counter(ChooseSpec::target_spell())]),
            VoteOption::new("life", vec![Effect::gain_life(2)]),
        ]);

        assert!(vote.get_target_spec().is_some());
        assert_eq!(vote.target_description(), "spell to counter");
    }
}
