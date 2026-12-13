//! Die results stored on an object (Centaur of Attention):
//!
//! - "roll five six-sided dice and store those results on it"
//! - "you may reroll any number of this creature's stored results"
//!
//! Both roll through the shared die-roll transaction, so roll replacements,
//! modifiers and die-roll triggers see ordinary simultaneous rolls (CR 706).
//! The results live on the source object and are read by
//! `Value::GreatestEqualStoredDieResultsOnSource`.

use crate::effect::EffectOutcome;
use crate::effects::helpers::resolve_player_filter;
use crate::effects::{CompletedEffectOutputs, EffectExecutor, ExecutionContext, ExecutionError};
use crate::game_state::GameState;

use super::die_roll_transaction::{DieRollCompletion, roll_dice_with_modifiers};

pub type RollAndStoreDieResultsEffect = ironsmith_core::RollAndStoreDieResultsEffect;
pub type RerollStoredDieResultsEffect = ironsmith_core::RerollStoredDieResultsEffect;

fn acquisition(ctx: &ExecutionContext) -> crate::linked_exile::LinkedExileAcquisition {
    ctx.source_snapshot
        .as_ref()
        .and_then(|s| s.queued_ability_origin())
        .and_then(crate::linked_exile::LinkedExileAcquisition::from_origin)
        .unwrap_or(crate::linked_exile::LinkedExileAcquisition::Printed)
}

crate::effect_defaults!(RollAndStoreDieResultsEffect => RollAndStoreDieResultsEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for RollAndStoreDieResultsEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        crate::effects::composition::execute_transaction_from_body(
            game,
            ctx,
            || CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            |game, ctx| {
                let player = resolve_player_filter(game, &self.player, ctx)?;
                if self.count == 0 || self.sides == 0 {
                    return Ok(CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::count(0),
                    ));
                }
                let Some(transaction) =
                    roll_dice_with_modifiers(game, ctx, player, self.count, self.sides)?
                else {
                    return Ok(CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::count(0),
                    ));
                };
                let results: Vec<u32> = transaction.rolls.iter().map(|roll| roll.result).collect();
                let displayed = results.iter().copied().max().unwrap_or(0);
                let count = results.len();
                if game
                    .object(ctx.source)
                    .is_some_and(|o| o.zone == crate::zone::Zone::Battlefield)
                    && !game.is_phased_out(ctx.source)
                {
                    game.update_stored_die_group(
                        ctx.source,
                        acquisition(ctx),
                        self.sides,
                        |stored| stored.extend(results),
                    );
                }
                transaction.complete_with_outputs(
                    game,
                    ctx,
                    player,
                    self.sides,
                    displayed,
                    DieRollCompletion::Simultaneous(None),
                    EffectOutcome::count(count as i64),
                )
            },
        )
    }
}

crate::effect_defaults!(RerollStoredDieResultsEffect => RerollStoredDieResultsEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for RerollStoredDieResultsEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        crate::effects::composition::execute_transaction_from_body(
            game,
            ctx,
            || CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            |game, ctx| {
                let player = resolve_player_filter(game, &self.player, ctx)?;
                let acquisition = acquisition(ctx);
                let stored: Vec<_> = game
                    .stored_die_groups(ctx.source)
                    .iter()
                    .filter(|g| g.acquisition == acquisition && !game.is_phased_out(ctx.source))
                    .flat_map(|g| {
                        g.results
                            .iter()
                            .enumerate()
                            .map(move |(slot, &value)| (g.sides, slot, value))
                    })
                    .collect();
                if stored.is_empty() {
                    return Ok(CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::count(0),
                    ));
                }
                // "any number": choose which stored results to reroll, from
                // none to all of them.
                let choice = crate::decisions::context::SelectOptionsContext::new(
                    player,
                    Some(ctx.source),
                    "Choose stored results to reroll",
                    stored
                        .iter()
                        .enumerate()
                        .map(|(index, (sides, _, result))| {
                            crate::decisions::context::SelectableOption::new(
                                index,
                                format!("Result {}: {result} (d{sides})", index + 1),
                            )
                        })
                        .collect(),
                    0,
                    stored.len(),
                );
                let mut chosen = ctx.decision_maker.decide_options(game, &choice);
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::count(0),
                    ));
                }
                chosen.sort_unstable();
                chosen.dedup();
                chosen.retain(|index| *index < stored.len());
                if chosen.is_empty() {
                    return Ok(CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::count(0),
                    ));
                }
                let count = chosen.len();
                let mut by_kind = std::collections::BTreeMap::<u32, Vec<usize>>::new();
                for index in chosen {
                    let (sides, slot, _) = stored[index];
                    by_kind.entry(sides).or_default().push(slot);
                }
                let mut transactions = Vec::with_capacity(by_kind.len());
                for (sides, slots) in by_kind {
                    let Some(transaction) =
                        roll_dice_with_modifiers(game, ctx, player, slots.len() as u32, sides)?
                    else {
                        return Ok(CompletedEffectOutputs::aggregate_only(
                            EffectOutcome::count(0),
                        ));
                    };
                    transactions.push((sides, slots, transaction));
                }
                let batch = game.alloc_child_event_provenance(
                    ctx.provenance,
                    crate::events::EventKind::DieRolled,
                );
                let mut outputs = Vec::with_capacity(transactions.len());
                for (sides, slots, transaction) in transactions {
                    game.update_stored_die_group(
                        ctx.source,
                        acquisition.clone(),
                        sides,
                        |results| {
                            for (slot, roll) in slots.iter().zip(&transaction.rolls) {
                                results[*slot] = roll.result;
                            }
                        },
                    );
                    let displayed = transaction
                        .rolls
                        .iter()
                        .map(|roll| roll.result)
                        .max()
                        .unwrap_or(0);
                    outputs.push(transaction.complete_with_outputs(
                        game,
                        ctx,
                        player,
                        sides,
                        displayed,
                        DieRollCompletion::Simultaneous(Some(batch)),
                        EffectOutcome::count(slots.len() as i64),
                    )?);
                }
                if outputs.len() == 1 {
                    return Ok(outputs.pop().unwrap());
                }
                Ok(CompletedEffectOutputs::with_primary_result(
                    EffectOutcome::count(count as i64),
                    outputs,
                ))
            },
        )
    }
}
