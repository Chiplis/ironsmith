// SPDX-License-Identifier: GPL-3.0-or-later
//! GameStateEvaluator.simulateUpcomingCombatThisTurn. Advance the trial
//! through damage and triggered effects, without replaying the current
//! priority window, beginning-of-main triggers or declarations already made.
use super::*;
use ironsmith::{
    TurnAction, TurnRunner, TurnRunnerState as State,
    decision::{AttackerDeclaration, BlockerDeclaration, DecisionMaker},
};

pub(super) fn result(r: GameResult, player: PlayerId) -> Option<Score> {
    Some(Score::terminal(match r {
        GameResult::Winner(w) if w == player => i32::MAX,
        GameResult::Winner(_) => i32::MIN,
        GameResult::Draw => 0,
        GameResult::Remaining(_) => return None,
    }))
}

pub(super) fn score(
    game: &mut GameState,
    queue: &mut TriggerQueue,
    chooser: &mut ForgeController,
    player: PlayerId,
    stats: DeckStats,
) -> Option<Score> {
    advance(game, queue, chooser, player, stats, false)
}

// Stop just before priority following block declarations. If there
// were no attackers CR 508.8 skips blockers, so use end of combat.
pub(super) fn to_blockers(
    game: &mut GameState,
    queue: &mut TriggerQueue,
    chooser: &mut ForgeController,
    player: PlayerId,
    stats: DeckStats,
) -> Option<()> {
    let reached = advance(game, queue, chooser, player, stats, true)?;
    (matches!(
        game.turn.step,
        Some(Step::DeclareBlockers | Step::EndCombat)
    ) && !matches!(reached.value, i32::MAX | i32::MIN))
    .then_some(())
}

fn advance(
    game: &mut GameState,
    queue: &mut TriggerQueue,
    chooser: &mut ForgeController,
    player: PlayerId,
    stats: DeckStats,
    stop_at_blocks: bool,
) -> Option<Score> {
    let start = match (game.turn.phase, game.turn.step) {
        (Phase::FirstMain, _) => State::FirstMainPriority,
        (Phase::Combat, Some(Step::BeginCombat)) => State::BeginCombatPriority,
        (Phase::Combat, Some(Step::DeclareAttackers)) => State::DeclareAttackersPriority,
        (Phase::Combat, Some(Step::DeclareBlockers)) => State::DeclareBlockersPriority,
        _ => return Some(Score::board(game, player, stats)),
    };
    if !stop_at_blocks
        && !game.battlefield.iter().any(|&id| {
            game.current_controller(id) == Some(game.turn.active_player)
                && game.calculated_card_types(id).contains(&CardType::Creature)
        })
    {
        return Some(Score::board(game, player, stats));
    }
    let mut runner = TurnRunner::from_state_for_sync(start);
    if let Some(combat) = &game.combat {
        *runner.combat_mut() = combat.clone();
    }
    // During a projection the controller only declares combat, pays
    // necessary costs and answers triggers. No further spells are planned.
    chooser.trial.as_mut()?.continuation = None;
    for _ in 0..64 {
        if !stop_at_blocks
            && matches!(
                runner.state(),
                State::CombatDamageRegularPriority
                    | State::EndCombat
                    | State::NextMain
                    | State::EndStep
            )
        {
            return Some(Score::board(game, player, stats));
        }
        match runner.advance(game, queue).ok()? {
            TurnAction::Continue => {}
            TurnAction::GameOver(outcome) => return result(outcome, player),
            TurnAction::TurnComplete => return Some(Score::board(game, player, stats)),
            TurnAction::RunPriority => {
                if stop_at_blocks
                    && matches!(
                        runner.state(),
                        State::DeclareBlockersPriority | State::EndCombatPriority
                    )
                {
                    return Some(Score::board(game, player, stats));
                }
                let mut cursor = None;
                for _ in 0..32 {
                    match ironsmith::game_loop::run_priority_segment_with(
                        game,
                        queue,
                        chooser,
                        &mut cursor,
                    )
                    .ok()?
                    {
                        ExecutionProgress::Pending(_) => return None,
                        ExecutionProgress::GameOver(outcome) => return result(outcome, player),
                        ExecutionProgress::Complete(()) if cursor.is_none() => break,
                        ExecutionProgress::Complete(()) => {}
                    }
                }
                if cursor.is_some() || chooser.trial.as_ref()?.failed {
                    return None;
                }
                runner.priority_done();
            }
            TurnAction::Decision(ctx) => respond(game, &mut runner, chooser, ctx)?,
        }
    }
    None
}

fn respond(
    g: &GameState,
    r: &mut TurnRunner,
    dm: &mut ForgeController,
    ctx: DecisionContext,
) -> Option<()> {
    use DecisionContext as D;
    match &ctx {
        D::Attackers(c) => r.respond_attackers(
            dm.decide_attackers(g, c)
                .into_iter()
                .map(|d| AttackerDeclaration {
                    creature: d.creature,
                    target: d.target,
                })
                .collect(),
        ),
        D::Blockers(c) => r.respond_blockers(
            dm.decide_blockers(g, c)
                .into_iter()
                .map(|d| BlockerDeclaration {
                    blocker: d.blocker,
                    blocking: d.blocking,
                })
                .collect(),
            c.player,
        ),
        D::SelectObjects(c) => r.respond_discard(dm.decide_objects(g, c)),
        D::Boolean(c) => r.respond_boolean(dm.decide_boolean(g, c)),
        D::SelectOptions(c) => r.respond_options(dm.decide_options(g, c)),
        D::ManaPayment(c) => r.respond_mana_payment(dm.decide_mana_payment(g, c)),
        D::Order(c) => r.respond_order(dm.decide_order(g, c)),
        D::Distribute(c) => r.respond_distribute(dm.decide_distribute(g, c)),
        D::Number(c) => r.respond_number(dm.decide_number(g, c)),
        D::TextInput(c) => r.respond_text(dm.decide_text(g, c)),
        D::Colors(c) => r.respond_colors(dm.decide_colors(g, c)),
        D::Counters(c) => r.respond_counters(dm.decide_counters(g, c)),
        D::Partition(c) => r.respond_partition(dm.decide_partition(g, c)),
        D::Proliferate(c) => r.respond_proliferate(dm.decide_proliferate(g, c)),
        D::Targets(c) => r.respond_targets(dm.decide_targets(g, c)),
        D::Priority(c) => r.respond_priority(dm.decide_priority(g, c)),
        _ => return None,
    }
    Some(())
}
