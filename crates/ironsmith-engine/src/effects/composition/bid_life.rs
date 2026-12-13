//! Life-bidding effects.

use crate::decision::DecisionMaker as _;
use crate::decisions::context::{BooleanContext, NumberContext};
use crate::effect::{Effect, EffectOutcome};
use crate::effects::helpers::resolve_single_object_for_effect;
use crate::effects::{
    CompletedEffectOutputs, ExecutionContext, ExecutionError, execute_effect_with_outputs,
};
use crate::events::cause::EventCause;
use crate::game_state::GameState;
use crate::ids::PlayerId;
use crate::target::ChooseSpec;

pub type BidLifeEffect = ironsmith_core::BidLifeEffect<Effect>;
pub use ironsmith_core::LifeBidStart;

fn active_players_in_turn_order(game: &GameState, start: PlayerId) -> Vec<PlayerId> {
    super::player_order::active_players_from(
        game,
        start,
        super::player_order::PlayerOrderBasis::TurnWithSeatingFallback,
    )
}

crate::effect_defaults!(BidLifeEffect => BidLifeEffect;
    CostCapability, PreparedActionCapability, ManaProductionCapability
);

impl crate::effects::EffectStructure for BidLifeEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        for effect in &self.winner_effects {
            visitor(effect);
        }
    }
}

impl crate::effects::TargetingCapability for BidLifeEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        self.target.as_ref()
    }

    fn target_description(&self) -> &'static str {
        "creature to auction"
    }
}

impl crate::effects::EffectForecast for BidLifeEffect {
    fn forecast_children(&self) -> crate::effects::ForecastChildren {
        crate::effects::ForecastChildren::Chosen
    }
}

impl crate::effects::EffectExecutor for BidLifeEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        super::compound::execute_transaction(
            game,
            ctx,
            || CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            |game, ctx| {
                if let Some(target) = &self.target {
                    resolve_single_object_for_effect(game, ctx, target)?;
                }

                // "You start the bidding with a bid of any number" (Pain's
                // Reward): the controller names the opening bid.
                let opening = match self.starting_bid {
                    LifeBidStart::Fixed(amount) => amount,
                    LifeBidStart::ControllerChooses => {
                        let decision = NumberContext::new(
                            ctx.controller,
                            Some(ctx.source),
                            0,
                            u32::MAX,
                            "Choose your opening life bid".to_string(),
                        );
                        let amount = ctx.decision_maker.decide_number(game, &decision);
                        if ctx.decision_maker.awaiting_choice() {
                            return Ok(CompletedEffectOutputs::aggregate_only(
                                EffectOutcome::count(0),
                            ));
                        }
                        amount
                    }
                };
                let (high_bidder, high_bid) = match opening {
                    amount => {
                        let original = ctx.controller;
                        let mut high_bidder = original;
                        let mut high_bid = amount;
                        let mut players = active_players_in_turn_order(game, original);
                        players.retain(|&p| game.player_is_within_source_range(original, p, Some(ctx.source)));
                        // "You and target spell's controller bid life"
                        // (Mages' Contest): only those two bid, in turn order.
                        if let Some(opponent) = &self.opponent {
                            let other = crate::effects::helpers::resolve_player_filter(
                                game, opponent, ctx,
                            )?;
                            players.retain(|&player_id| {
                                player_id == original || player_id == other
                            });
                        }
                        if players.len() > 1 {
                            let mut index = players
                                .iter()
                                .position(|&player_id| player_id == high_bidder)
                                .map(|pos| (pos + 1) % players.len())
                                .unwrap_or(0);
                            let mut passes_since_raise = 0usize;
                            while passes_since_raise < players.len().saturating_sub(1) {
                                let player_id = players[index];
                                let chosen_bid = if high_bid < u32::MAX {
                                    let top_decision = BooleanContext::new(
                                        player_id,
                                        Some(ctx.source),
                                        format!("Top the high bid of {high_bid} life?"),
                                    );
                                    if !ctx.decision_maker.decide_boolean(game, &top_decision) {
                                        0
                                    } else {
                                        if ctx.decision_maker.awaiting_choice() {
                                            return Ok(CompletedEffectOutputs::aggregate_only(
                                                EffectOutcome::count(0),
                                            ));
                                        }
                                        let min_bid = high_bid.saturating_add(1);
                                        let decision = NumberContext::new(
                                            player_id,
                                            Some(ctx.source),
                                            min_bid,
                                            u32::MAX,
                                            format!("Choose a life bid greater than {high_bid}"),
                                        );
                                        ctx.decision_maker.decide_number(game, &decision)
                                    }
                                } else {
                                    0
                                };
                                if ctx.decision_maker.awaiting_choice() {
                                    return Ok(CompletedEffectOutputs::aggregate_only(
                                        EffectOutcome::count(0),
                                    ));
                                }
                                if chosen_bid > high_bid {
                                    high_bidder = player_id;
                                    high_bid = chosen_bid;
                                    passes_since_raise = 0;
                                } else {
                                    passes_since_raise += 1;
                                }
                                index = (index + 1) % players.len();
                            }
                        }
                        (high_bidder, high_bid)
                    }
                };

                let mut outcomes = Vec::new();
                outcomes.push(execute_effect_with_outputs(
                    game,
                    &Effect::new(crate::effects::LoseLifeEffect::new(
                        high_bid,
                        ChooseSpec::SpecificPlayer(high_bidder),
                    )),
                    ctx,
                )?);

                if ctx.decision_maker.awaiting_choice() {
                    return Ok(CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::count(0),
                    ));
                }

                // "If you win the bidding, counter that spell."
                if self.controller_must_win && high_bidder != ctx.controller {
                    return Ok(CompletedEffectOutputs::from_children(
                        outcomes,
                        EffectOutcome::aggregate,
                    ));
                }
                let winner_result = super::execute_with_source::with_actor_binding(
                    ctx,
                    high_bidder,
                    Some(EventCause::from_effect(ctx.source, high_bidder)),
                    |ctx| {
                        super::sequence::execute_ordered_children_with_outputs(
                            game,
                            ctx,
                            &self.winner_effects,
                        )
                    },
                );
                outcomes.extend(winner_result?);

                Ok(CompletedEffectOutputs::from_children(
                    outcomes,
                    EffectOutcome::aggregate,
                ))
            },
        )
    }
}
