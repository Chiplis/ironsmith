//! "<player> activates a mana ability of each land they control".
//!
//! Drain Power, Pygmy Hippo: for each land the player controls, that player
//! chooses one of its mana abilities whose costs they can pay and activates it
//! (CR 605.3a: an instruction may tell a player to activate a mana ability).
//! A land with no activatable mana ability (already tapped, for example) is
//! skipped.

use crate::effect::EffectOutcome;
use crate::effects::composition::scoped_choice::{SingleChoicePolicy, select_typed_option};
use crate::effects::helpers::resolve_player_filter;
use crate::effects::{CompletedEffectOutputs, EffectExecutor, ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::types::CardType;

pub type ActivateManaAbilityOfEachLandEffect = ironsmith_core::ActivateManaAbilityOfEachLandEffect;

/// The lands `player` controls, in battlefield order.
fn controlled_lands(game: &GameState, player: PlayerId) -> Vec<ObjectId> {
    game.battlefield
        .iter()
        .copied()
        .filter(|&id| !game.is_phased_out(id))
        .filter(|&id| {
            game.object(id)
                .is_some_and(|object| game.controller_of(object) == player)
                && game.current_has_card_type(id, CardType::Land)
        })
        .collect()
}

/// Indices of the land's mana abilities `player` can activate right now.
fn activatable_mana_abilities(game: &GameState, player: PlayerId, land: ObjectId) -> Vec<usize> {
    let ability_count = game
        .current_abilities(land)
        .map_or(0, |abilities| abilities.len());
    (0..ability_count)
        .filter(|&index| {
            crate::special_actions::can_activate_mana_ability_check(game, player, land, index)
                .is_ok()
        })
        .collect()
}

crate::effect_defaults!(ActivateManaAbilityOfEachLandEffect => ActivateManaAbilityOfEachLandEffect;
    EffectStructure, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::TargetingCapability for ActivateManaAbilityOfEachLandEffect {
    fn directly_mentions_player_filter(&self, needle: &crate::target::PlayerFilter) -> bool {
        self.player.mentions_player_filter(needle)
    }
}

impl EffectExecutor for ActivateManaAbilityOfEachLandEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        let player = resolve_player_filter(game, &self.player, ctx)?;
        if game.player(player).is_none() {
            return Err(ExecutionError::InvalidTarget);
        }
        let mut activated = 0i32;
        let mut children = Vec::new();
        for land in controlled_lands(game, player) {
            // An earlier activation may have moved or changed this land.
            if !game.battlefield.contains(&land) {
                continue;
            }
            let abilities = activatable_mana_abilities(game, player, land);
            let ability_index = match abilities.as_slice() {
                [] => continue,
                [only] => *only,
                _ => {
                    let land_name = game
                        .object(land)
                        .map(|object| object.name.to_string())
                        .unwrap_or_else(|| "a land".to_string());
                    let options = abilities
                        .iter()
                        .enumerate()
                        .map(|(position, index)| {
                            (
                                *index,
                                format!("{land_name}: mana ability {}", position + 1),
                            )
                        })
                        .collect::<Vec<_>>();
                    let chosen = select_typed_option(
                        game,
                        ctx,
                        player,
                        &format!("Choose a mana ability of {land_name} to activate"),
                        &options,
                        SingleChoicePolicy::First,
                    )?;
                    if ctx.decision_maker.awaiting_choice() {
                        break;
                    }
                    let Some(index) = chosen else {
                        continue;
                    };
                    index
                }
            };
            let completed = match crate::special_actions::perform_activate_mana_ability_restricted_colors_with_outputs(
                game, player, land, ability_index, None, ctx.decision_maker,
            ) {
                Ok(completed) => completed,
                Err(crate::special_actions::ActionError::ExecutionFailure { error, .. }) => {
                    return Err(error);
                }
                Err(_) if ctx.decision_maker.awaiting_choice() => break,
                Err(_) => continue,
            };
            if ctx.decision_maker.awaiting_choice() {
                break;
            }
            let activation = completed.activation_notification.ok_or_else(|| {
                ExecutionError::IncompleteEvidence(
                    "completed land mana activation has no prepared notification".into(),
                )
            })?;
            children.extend(completed.outputs);
            // CR 605.4a: resolve mana triggers before the next land or the
            // instruction that empties the pool. Ordinary triggers stay pending.
            match crate::mana_payment::finish_mana_activation_with_outputs(
                game,
                activation,
                ctx.decision_maker,
            ) {
                Ok(outputs) => children.extend(outputs),
                Err(crate::game_loop::GameLoopError::ExecutionFailed(error)) => return Err(error),
                Err(crate::game_loop::GameLoopError::MandatoryLoopDraw) => {
                    game.mark_mandatory_loop_draw();
                    break;
                }
                Err(error) => return Err(ExecutionError::InternalError(error.to_string())),
            }
            if ctx.decision_maker.awaiting_choice() {
                break;
            }
            activated += 1;
        }
        let mut outputs = CompletedEffectOutputs::aggregate_only(EffectOutcome::count(activated));
        outputs.retain_published_children(children);
        Ok(outputs)
    }
}
