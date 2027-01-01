//! Drive the same engine turn for real games and hypothetical combat lines.
//! Only the fixture decks from main.rs are supported.
use crate::{Agent, GameState, PlayerId, Seat, TriggerQueue, joint, plans, policy::Dense};
use ironsmith::decision::{AttackerDeclaration, BlockerDeclaration, DecisionMaker, GameResult};
use ironsmith::decisions::context::DecisionContext;
use ironsmith::{
    ExecutionProgress, TurnAction, TurnRunner, TurnRunnerState, run_priority_loop_with,
};

pub const VALUE_SCHEMA: &str = "ironsmith-postcombat-v1";
pub type Features = [f32; 20];

/// At the start of the second main phase the active player just attacked.
/// Only public information enters the evaluator, even in a speculative line.
pub fn features(game: &GameState) -> Features {
    projected_features(game, &[], &[])
}

pub fn projected_features(
    game: &GameState,
    dead: &[ironsmith::ObjectId],
    tapping: &[ironsmith::ObjectId],
) -> Features {
    let mut x = [0.; 20];
    let active = game.turn.active_player.index();
    for side in 0..2 {
        let player = &game.players[active ^ side];
        x[10 * side] = player.life as f32 / 20.;
        x[10 * side + 1] = player.hand.len() as f32 / 7.;
    }
    for &id in &game.battlefield {
        if dead.contains(&id) {
            continue;
        }
        let obj = game.object(id).expect("battlefield object");
        let start = 10 * (game.controller_of(obj).index() ^ active);
        let side = &mut x[start..start + 10];
        if obj.is_land() {
            side[2] += 0.125;
        }
        if obj.is_creature() {
            let power = obj.power().unwrap_or(0) as f32;
            let toughness = obj.toughness().unwrap_or(0) as f32;
            side[3] += 0.125;
            side[4] += power / 20.;
            side[5] += toughness / 20.;
            side[6] = side[6].max(power / 6.);
            side[7] = side[7].max(toughness / 6.);
            if !game.is_tapped(id) && !tapping.contains(&id) {
                side[8] += 0.125;
                side[9] += power / 20.;
            }
        }
    }
    x
}

#[derive(Clone, Copy, Default)]
pub struct SearchStats {
    pub predicted: u64,
    pub revised: u64,
    pub replies: u64,
    pub nodes: u64,
}

impl SearchStats {
    pub fn merge(&mut self, other: Self) {
        self.predicted += other.predicted;
        self.revised += other.revised;
        self.replies += other.replies;
        self.nodes += other.nodes;
    }
}

#[derive(Clone)]
pub(crate) struct Duel {
    pub(crate) game: GameState,
    pub(crate) queue: TriggerQueue,
    pub(crate) runner: TurnRunner,
    turn_steps: usize,
}

impl Duel {
    pub(crate) fn new(game: GameState) -> Self {
        Self {
            game,
            queue: TriggerQueue::new(),
            runner: TurnRunner::new(),
            turn_steps: 0,
        }
    }

    // Only the acting seat's network is consulted. In particular the
    // opponent's hidden cards and actual choice policy are not an oracle.
    // Previews can consult the plan ranker, but never recurse into search.
    fn choose<T: Clone>(
        &self,
        agent: &mut Agent<'_>,
        player: PlayerId,
        base: Vec<T>,
        expand: impl FnOnce(Vec<T>) -> Vec<Vec<T>>,
        encode: impl Fn(&crate::policy::Model, &[T], bool) -> joint::Row,
        snapshot: impl FnOnce(&[Vec<T>]) -> serde_json::Value,
        apply: Option<impl Fn(&mut TurnRunner, Vec<T>)>,
    ) -> Result<Vec<T>, String> {
        let seat = player.index();
        let Seat::Network(model) = agent.seats[seat] else {
            return Ok(base);
        };
        let search = model.value.as_ref().zip(apply);
        if search.is_none() && model.plans.is_none() {
            return Ok(base);
        };
        let mut plans = expand(base);
        if plans.len() == 1 {
            return Ok(plans.pop().unwrap());
        }
        let mut rows: Vec<_> = if agent.plan_expert || model.plans.is_some() {
            plans
                .iter()
                .enumerate()
                .map(|(i, p)| encode(model, p, i == 0))
                .collect()
        } else {
            vec![]
        };
        let prior = if let Some(ranker) = &model.plans {
            let index = joint::rank(ranker, &rows);
            agent.ranked[seat] += 1;
            agent.reranked[seat] += u64::from(index != 0);
            index
        } else {
            0
        };
        if agent.export_menus {
            let kind = if player == self.game.turn.active_player {
                1
            } else {
                2
            };
            agent.samples.push(
                serde_json::json!({"seat":seat,"kind":kind,"rows":rows,"prior":prior,
                "position":snapshot(&plans)}),
            );
        }
        let Some((value, apply)) = search else {
            // The opponent head is used only inside an attack preview.
            // Its prior is reconstructed from our own public plan scorer.
            if let Some(net) = &model.opponent
                && player != self.game.turn.active_player
            {
                for (i, row) in rows.iter_mut().enumerate() {
                    row[21] = (i == prior) as u8 as f32;
                }
                let predicted = joint::rank(net, &rows);
                agent.search_stats[seat].predicted += 1;
                agent.search_stats[seat].revised += u64::from(predicted != prior);
                return Ok(plans.swap_remove(predicted));
            }
            return Ok(plans.swap_remove(prior));
        };
        let mut scores = Vec::new();
        let mut best = 0;
        let mut best_score = f32::NEG_INFINITY;
        for (i, plan) in plans.iter().enumerate() {
            let mut line = self.clone();
            apply(&mut line.runner, plan.clone());
            let mut preview = Agent::predictor(model, &agent.lists);
            let score = line.evaluate(&mut preview, player, value, model.reply_weight)?;
            for stats in preview.search_stats {
                agent.search_stats[seat].merge(stats);
            }
            // Keep the policy choice if it is within three percentage points.
            let adjusted = score + if i == prior { 0.03 } else { 0. };
            if agent.plan_expert {
                scores.push(adjusted);
            }
            if adjusted > best_score {
                best = i;
                best_score = adjusted;
            }
        }
        agent.searched[seat] += 1;
        agent.changed[seat] += u64::from(best != prior);
        if agent.plan_expert {
            let kind = if player == self.game.turn.active_player {
                1
            } else {
                2
            };
            agent
                .samples
                .push(serde_json::json!({"seat":seat, "kind":kind, "rows":rows,
                "chosen":best, "prior":prior, "scores":scores}));
        }
        Ok(plans.swap_remove(best))
    }

    // Preview only through combat. The fixture decks have no possible
    // responses from hand here. Block with the actor's own frozen policy.
    fn combat_after(
        &self,
        lists: &crate::interaction::Lists,
        plan: Vec<AttackerDeclaration>,
        model: &crate::policy::Model,
    ) -> Result<(Vec<f32>, Option<f32>), String> {
        let mut line = self.clone();
        line.runner.respond_attackers(plan);
        let mut preview = Agent::predictor(model, lists);
        let active = self.game.turn.active_player;
        loop {
            if matches!(line.runner.state(), TurnRunnerState::NextMain) {
                return Ok((crate::advanced::board(&line.game), None));
            }
            if matches!(line.runner.state(), TurnRunnerState::Complete)
                || line.game.turn.active_player != active
            {
                return Err("attack preview crossed postcombat boundary".into());
            }
            if let Some(result) = line.step(&mut preview, false)? {
                let terminal = match result {
                    GameResult::Winner(p) => {
                        if p == active {
                            1.
                        } else {
                            0.
                        }
                    }
                    GameResult::Draw => 0.5,
                    _ => return Err("unfinished combat preview".into()),
                };
                return Ok((vec![0.; crate::advanced::BOARD], Some(terminal)));
            }
        }
    }

    fn attack_menu(
        &self,
        agent: &mut Agent<'_>,
        ctx: &ironsmith::decisions::context::AttackersContext,
        base: Vec<AttackerDeclaration>,
        model: &crate::policy::Model,
    ) -> Result<Vec<AttackerDeclaration>, String> {
        let start = agent.audit.then(std::time::Instant::now);
        let mut options = plans::attacks(ctx, base);
        if options.len() == 1 {
            return Ok(options.pop().unwrap());
        }
        let joint_rows: Vec<_> = options
            .iter()
            .enumerate()
            .map(|(i, plan)| joint::attack(&agent.lists, &self.game, model, plan, i == 0))
            .collect();
        let prior = joint::rank(model.plans.as_ref().unwrap(), &joint_rows);
        let before = crate::advanced::board(&self.game);
        let rows: Vec<_> = options
            .iter()
            .enumerate()
            .map(|(i, plan)| {
                crate::advanced::attack(&self.game, plan, i == prior, &joint_rows[i], &before)
            })
            .collect();
        let preview = || {
            options
                .iter()
                .map(|p| self.combat_after(&agent.lists, p.clone(), model))
                .collect::<Result<Vec<_>, _>>()
        };
        if agent.collect_combat {
            let estimates: Vec<_> = options
                .iter()
                .map(|p| crate::projection::estimate(&agent.lists, &self.game, model, p))
                .collect();
            let outcomes = if agent.observe { vec![] } else { preview()? };
            agent
                .samples
                .push(serde_json::json!({"prior":prior,"rows":rows,"outcomes":outcomes,"estimates":estimates}));
            return Ok(options.swap_remove(prior));
        }
        let head = model.combat.as_ref().unwrap();
        let seat = ctx.player.index();
        let proposed = head.plan(&rows);
        let fast_ns = start.map(|t| t.elapsed().as_nanos() as u64);
        agent.ranked[seat] += 1;
        agent.reranked[seat] += u64::from(proposed != prior);
        let chosen = if head.lookahead {
            let outcomes = preview()?;
            let pick = head.search(proposed, &outcomes);
            agent.searched[seat] += 1;
            agent.changed[seat] += u64::from(pick != proposed);
            if outcomes[pick].1 == Some(1.) && outcomes[prior].1 != Some(1.) {
                *agent.events[seat].entry("new_lethal_attacks").or_default() += 1;
            }
            pick
        } else if let Some(student) = &head.student {
            let belief = (head.open_decks && agent.lists.interactive())
                .then(|| crate::interaction::Belief::new(&self.game, &agent.lists, ctx.player));
            let mut estimates = vec![];
            let mut prior_scores = Vec::new();
            let mut tables = vec![];
            let mut risk_rows = vec![];
            let mut best = (0, f32::NEG_INFINITY);
            let mut incumbent = (0, f32::NEG_INFINITY);
            let mut dry = (0, f32::NEG_INFINITY);
            for (i, plan) in options.iter().enumerate() {
                if let Some(b) = &belief {
                    let (row, p, table) = crate::projection::interactive(
                        &agent.lists,
                        &self.game,
                        model,
                        plan,
                        b,
                        student,
                        agent.practice,
                    );
                    let bonus = if i == proposed { 0.03 } else { 0. };
                    if p + bonus > incumbent.1 {
                        incumbent = (i, p + bonus);
                    }
                    let mut score = p;
                    if agent.practice || head.timing.is_some() {
                        let x = crate::reserve::risk(&row, &before, &joint_rows[i], b, p);
                        if let Some(net) = &head.timing {
                            score = net.score(&x);
                        }
                        risk_rows.push(x);
                    }
                    // Score the same menu with only the public threat
                    // removed. Never feed bluff metadata to either policy.
                    let mut empty = *b;
                    empty.probabilities = [1., 0., 0., 0.];
                    let plain = table
                        .choice(b.pump as usize + 2 * b.burn as usize, empty.probabilities)
                        .0;
                    let plain = head.timing.as_ref().map_or(plain, |net| {
                        net.score(&crate::reserve::risk(
                            &row,
                            &before,
                            &joint_rows[i],
                            &empty,
                            plain,
                        ))
                    });
                    if plain + bonus > dry.1 {
                        dry = (i, plain + bonus);
                    }
                    if agent.practice {
                        tables.push(table);
                    }
                    if head.joint_value {
                        prior_scores.push(score);
                    }
                    let adjusted = score + bonus;
                    if adjusted > best.1 {
                        best = (i, adjusted);
                    }
                    estimates.push(row);
                } else {
                    estimates.push(crate::projection::estimate(
                        &agent.lists,
                        &self.game,
                        model,
                        plan,
                    ));
                }
            }
            let original =
                crate::advanced::CombatModel::projected_pick(student, proposed, &estimates);
            let pick = if let Some(b) = belief {
                if agent.practice {
                    let samples = crate::reserve::lesson(
                        &self.game,
                        &agent.lists,
                        ctx.player,
                        proposed,
                        &b,
                        &tables,
                    );
                    agent.lessons.push(serde_json::json!({"seat":seat,"next":agent.combat_boards.len(),"reserve":samples,"risk":risk_rows[best.0]}));
                }
                if agent.self_play {
                    agent.samples.push(serde_json::json!({"seat":seat,"options":options.len(),
                        "prior":original,"chosen":best.0,"response_probabilities":b.probabilities}));
                }
                if best.0 != incumbent.0 {
                    *agent.events[seat].entry("exposure_changes").or_default() += 1;
                    if b.probabilities[2] + b.probabilities[3] > 0. {
                        *agent.events[seat]
                            .entry("changes_facing_removal")
                            .or_default() += 1;
                        if joint_rows[best.0][24] < joint_rows[incumbent.0][24] {
                            *agent.events[seat].entry("less_power_exposed").or_default() += 1;
                        }
                    }
                }
                if b.probabilities[0] < 1. {
                    *agent.events[seat].entry("possible_response").or_default() += 1;
                }
                if best.0 != original {
                    *agent.events[seat].entry("interaction_changes").or_default() += 1;
                }
                best.0
            } else {
                original
            };
            let pick = if head.joint_value {
                if belief.is_none() {
                    prior_scores = estimates
                        .iter()
                        .map(|x| {
                            if x[crate::advanced::BOARD] > 0. {
                                2.
                            } else {
                                1. / (1. + (-student.score(&x[..crate::advanced::BOARD])).exp())
                            }
                        })
                        .collect();
                }
                let revised = head.combine(&rows, &estimates, &prior_scores, proposed);
                if revised != pick {
                    *agent.events[seat].entry("joint_value_changes").or_default() += 1;
                }
                revised
            } else {
                pick
            };
            let pick = if agent.prompts.strategy {
                let alt = (0..options.len())
                    .filter(|&i| i != pick && rows[i] != rows[pick])
                    .max_by_key(|&i| {
                        (
                            i == proposed,
                            i == prior,
                            options[i].is_empty() != options[pick].is_empty(),
                            options[i].len().abs_diff(options[pick].len()),
                        )
                    });
                if let Some(other) = alt {
                    let take=agent.prompts.record_strategy(serde_json::json!({"kind":"attack","p":seat,
                        "turn":self.game.turn.turn_number,"alt":false,"rows":[&rows[pick],&rows[other]],
                        "projected":[&estimates[pick],&estimates[other]]}));
                    if take { other } else { pick }
                } else {
                    pick
                }
            } else {
                pick
            };
            if agent.signals[seat ^ 1] {
                let counters = &mut agent.events[seat ^ 1];
                *counters.entry("bluff_tested").or_default() += 1;
                if belief.is_some() && dry.0 != pick {
                    *counters.entry("bluff_changed_attack").or_default() += 1;
                    if options[pick].len() < options[dry.0].len() {
                        *counters.entry("bluff_fewer_attackers").or_default() += 1;
                    }
                }
            }
            // Audit the same decision with frozen v8 weights. Normal arena
            // play never takes this branch or constructs teacher outcomes.
            if let (Some(t), Some(fast_ns)) = (start, fast_ns) {
                let student_ns = t.elapsed().as_nanos() as u64;
                let timer = std::time::Instant::now();
                let outcomes = preview()?;
                let teacher = head.search(proposed, &outcomes);
                let search_ns = fast_ns + timer.elapsed().as_nanos() as u64;
                let control = head.frozen_projection(proposed, &estimates);
                agent.samples.push(serde_json::json!({
                    "seat":seat,"options":options.len(),"fast":proposed,"student":pick,
                    "control":control,"search":teacher,"fast_ns":fast_ns,
                    "student_ns":student_ns,"search_ns":search_ns
                }));
            }
            if pick != proposed {
                *agent.events[seat].entry("student_changes").or_default() += 1;
            }
            pick
        } else {
            proposed
        };
        for (name, changed) in [
            ("attack_menus", true),
            ("planner_changes", proposed != prior),
            ("search_changes", head.lookahead && chosen != proposed),
            ("final_attack_changes", chosen != prior),
        ] {
            if changed {
                *agent.events[seat].entry(name).or_default() += 1;
            }
        }
        Ok(options.swap_remove(chosen))
    }

    fn evaluate(
        &mut self,
        preview: &mut Agent<'_>,
        player: PlayerId,
        value: &Dense,
        reply_weight: f32,
    ) -> Result<f32, String> {
        let active = self.game.turn.active_player;
        loop {
            if matches!(self.runner.state(), TurnRunnerState::NextMain) {
                let logit = value.score(&features(&self.game));
                let mut p = 1. / (1. + (-logit).exp());
                if reply_weight > 0. {
                    let (forecast, nodes) = crate::reply::forecast(&self.game, value);
                    let stats = &mut preview.search_stats[player.index()];
                    stats.replies += 1;
                    stats.nodes += nodes as u64;
                    p += reply_weight * (forecast - p);
                }
                return Ok(if active == player { p } else { 1. - p });
            }
            if matches!(self.runner.state(), TurnRunnerState::Complete)
                || self.game.turn.active_player != active
            {
                return Err("combat preview missed its evaluation boundary".into());
            }
            if let Some(result) = self.step(preview, false)? {
                // A certain win/loss outranks even a saturated prediction.
                return match result {
                    GameResult::Winner(w) => Ok(if player == w { 2. } else { -1. }),
                    GameResult::Draw => Ok(0.5),
                    _ => Err("partial game in combat preview".into()),
                };
            }
        }
    }

    pub(crate) fn plan_attackers(
        &self,
        agent: &mut Agent<'_>,
        ctx: &ironsmith::decisions::context::AttackersContext,
        search: bool,
    ) -> Result<Vec<AttackerDeclaration>, String> {
        let plan: Vec<_> = agent
            .decide_attackers(&self.game, ctx)
            .into_iter()
            .map(|a| AttackerDeclaration {
                creature: a.creature,
                target: a.target,
            })
            .collect();
        if agent.delegates(ctx.player, crate::agent::DELEGATE_COMBAT) {
            return crate::fallback::attackers(&self.game, self.runner.combat(), ctx, plan);
        }
        // The attack network models one opposing player. Permanent
        // defenders and multiple destinations use the native menu.
        let conventional = ctx.attacker_options.iter().all(|o| {
            matches!(
                o.valid_targets.as_slice(),
                [ironsmith::combat_state::AttackTarget::Player(_)]
            )
        });
        let plan = if !conventional {
            plan
        } else if search
            && let Seat::Network(model) = agent.seats[ctx.player.index()]
            && (agent.collect_combat || model.combat.is_some())
        {
            self.attack_menu(agent, ctx, plan, model)?
        } else {
            let lists = agent.lists.clone();
            self.choose(
                agent,
                ctx.player,
                plan,
                |p| plans::attacks(ctx, p),
                |model, p, base| joint::attack(&lists, &self.game, model, p, base),
                |p| crate::menus::attacks(&self.game, ctx, p),
                search.then_some(TurnRunner::respond_attackers),
            )?
        };
        let plan = if conventional {
            crate::battle::attack(agent, &self.game, ctx, plan)
        } else {
            plan
        };
        let plan = if conventional {
            crate::planner::attack(agent, &self.game, ctx, plan)
        } else {
            plan
        };
        let plan = if conventional {
            crate::impact::attack(agent, &self.game, self.runner.combat(), ctx, plan)
        } else {
            plan
        };
        let plan = crate::fallback::attackers(&self.game, self.runner.combat(), ctx, plan)?;
        Ok(plan)
    }

    pub(crate) fn plan_blockers(
        &self,
        agent: &mut Agent<'_>,
        ctx: &ironsmith::decisions::context::BlockersContext,
        search: bool,
    ) -> Result<Vec<BlockerDeclaration>, String> {
        let plan: Vec<_> = agent
            .decide_blockers(&self.game, ctx)
            .into_iter()
            .map(|b| BlockerDeclaration {
                blocker: b.blocker,
                blocking: b.blocking,
            })
            .collect();
        if agent.delegates(ctx.player, crate::agent::DELEGATE_COMBAT) {
            return crate::fallback::blockers(&self.game, self.runner.combat(), ctx, plan);
        }
        let plan = self.choose(
            agent,
            ctx.player,
            plan,
            |p| plans::blocks(ctx, p),
            |_, p, base| joint::block(&self.game, ctx, p, base),
            |p| crate::menus::blocks(&self.game, ctx, p),
            search.then_some(|runner: &mut TurnRunner, p| runner.respond_blockers(p, ctx.player)),
        )?;

        let seat = ctx.player.index();
        let plan = if let Some(head) = crate::mechanics::net(agent.seats[seat]) {
            crate::mechanics::refine(&self.game, ctx, plan, head, &mut agent.events[seat])
        } else {
            plan
        };
        let plan = crate::battle::defend(agent, &self.game, self.runner.combat(), ctx, plan);
        let plan = crate::impact::block(agent, &self.game, self.runner.combat(), ctx, plan);
        let plan = crate::fallback::blockers(&self.game, self.runner.combat(), ctx, plan)?;
        Ok(plan)
    }

    pub(crate) fn step(
        &mut self,
        agent: &mut Agent<'_>,
        search: bool,
    ) -> Result<Option<GameResult>, String> {
        self.step_with_cursor(agent, search, None)
    }

    pub(crate) fn step_with_cursor(
        &mut self,
        agent: &mut Agent<'_>,
        search: bool,
        cursor: Option<&mut Option<Box<ironsmith::PriorityLoopState>>>,
    ) -> Result<Option<GameResult>, String> {
        agent.ready()?;
        let action = if cursor.as_ref().is_some_and(|c| c.is_some()) {
            TurnAction::RunPriority
        } else {
            self.turn_steps += 1;
            if self.turn_steps > 4096 {
                return Err("AI turn step limit reached".into());
            }
            self.runner
                .advance(&mut self.game, &mut self.queue)
                .map_err(|e| e.to_string())?
        };
        macro_rules! answer {
            ($ctx:expr,$decide:ident,$respond:ident) => {{
                let choice = agent.$decide(&self.game, &$ctx);
                agent.ready()?;
                self.runner.$respond(choice)
            }};
        }
        match action {
            TurnAction::Continue => {}
            TurnAction::GameOver(result) => return Ok(Some(result)),
            TurnAction::TurnComplete => {
                self.game.next_turn();
                self.turn_steps = 0;
                agent.next_turn();
                agent.signals[self.game.turn.active_player.index()] = false;
                self.runner = TurnRunner::new();
            }
            TurnAction::RunPriority => {
                if agent.guide.is_some() {
                    agent.guide_runner = Some(self.runner.clone());
                }
                let progress = match cursor {
                    Some(cursor) => {
                        let result = ironsmith::game_loop::run_priority_segment_with(
                            &mut self.game, &mut self.queue, agent, cursor,
                        );
                        if cursor.is_some() && matches!(result, Ok(ExecutionProgress::Complete(()))) {
                            agent.ready()?;
                            return Ok(None);
                        }
                        result
                    }
                    None => run_priority_loop_with(&mut self.game, &mut self.queue, agent),
                };
                agent.ready()?;
                let progress = progress.map_err(|e| e.to_string())?;
                match progress {
                    ExecutionProgress::Complete(()) => self.runner.priority_done(),
                    ExecutionProgress::GameOver(result) => return Ok(Some(result)),
                    ExecutionProgress::Pending(_) => return Err("priority suspended".into()),
                }
            }
            TurnAction::Decision(ctx) => match ctx {
                DecisionContext::Attackers(ctx) => {
                    if let Some(hook) = agent.guide.clone() {
                        // A native search may fork this combat window first.
                        let state =
                            ironsmith::PriorityLoopState::new(self.game.players_in_game());
                        let wrapped = DecisionContext::Attackers(ctx.clone());
                        hook(agent, &self.game, Some(&self.runner), &self.queue, &state, &wrapped);
                    }
                    let plan = if agent.scratch[ctx.player.index()] {
                        vec![]
                    } else {
                        self.plan_attackers(agent, &ctx, search)?
                    };
                    let plan = if let Some(port) = (if agent.scratch[ctx.player.index()] {
                        &agent.scratch_port
                    } else {
                        &agent.port
                    }) {
                        port.attacks(&self.game, &agent.lists, &ctx, plan)
                    } else {
                        plan
                    };
                    if agent.expert {
                        agent.attacks(&self.game, &ctx, Some(&plan));
                    }
                    crate::mechanics::attacks(
                        &mut agent.events[ctx.player.index()],
                        &self.game,
                        &plan,
                    );
                    self.runner.respond_attackers(plan);
                }
                DecisionContext::Blockers(ctx) => {
                    if let Some(hook) = agent.guide.clone() {
                        // A native search may fork this combat window first.
                        let state =
                            ironsmith::PriorityLoopState::new(self.game.players_in_game());
                        let wrapped = DecisionContext::Blockers(ctx.clone());
                        hook(agent, &self.game, Some(&self.runner), &self.queue, &state, &wrapped);
                    }
                    let plan = if agent.scratch[ctx.player.index()] {
                        vec![]
                    } else {
                        self.plan_blockers(agent, &ctx, search)?
                    };
                    let plan = if let Some(port) = (if agent.scratch[ctx.player.index()] {
                        &agent.scratch_port
                    } else {
                        &agent.port
                    }) {
                        port.blocks(&self.game, &agent.lists, &ctx, plan)
                    } else {
                        plan
                    };
                    let seat = ctx.player.index();
                    if agent.expert {
                        agent.blocks(&self.game, &ctx, Some(&plan));
                    }
                    for b in &plan {
                        use ironsmith_core::StaticAbilityId as K;
                        for (key, name) in [
                            (K::Defender, "defender_blocks"),
                            (K::Shadow, "shadow_blocks"),
                            (K::Horsemanship, "horsemanship_blocks"),
                        ] {
                            if crate::mechanics::has(&self.game, b.blocker, key) {
                                *agent.events[seat].entry(name).or_default() += 1;
                            }
                        }
                        if crate::mechanics::has(&self.game, b.blocking, K::Flying)
                            && crate::mechanics::has(&self.game, b.blocker, K::Reach)
                        {
                            *agent.events[seat].entry("reach_vs_flying").or_default() += 1;
                        }
                    }
                    self.runner.respond_blockers(plan, ctx.player);
                }
                DecisionContext::Boolean(c) => answer!(c, decide_boolean, respond_boolean),
                DecisionContext::Number(c) => answer!(c, decide_number, respond_number),
                DecisionContext::TextInput(c) => answer!(c, decide_text, respond_text),
                DecisionContext::SelectObjects(c) => answer!(c, decide_objects, respond_discard),
                DecisionContext::SelectOptions(c) => answer!(c, decide_options, respond_options),
                DecisionContext::Order(c) => answer!(c, decide_order, respond_order),
                DecisionContext::Colors(c) => answer!(c, decide_colors, respond_colors),
                DecisionContext::Counters(c) => answer!(c, decide_counters, respond_counters),
                DecisionContext::Partition(c) => answer!(c, decide_partition, respond_partition),
                DecisionContext::Proliferate(c) => {
                    answer!(c, decide_proliferate, respond_proliferate)
                }
                DecisionContext::Targets(c) => answer!(c, decide_targets, respond_targets),
                DecisionContext::Priority(c) => answer!(c, decide_priority, respond_priority),
                DecisionContext::ManaPayment(c) => {
                    answer!(c, decide_mana_payment, respond_mana_payment)
                }
                DecisionContext::Modes(c) => {
                    use ironsmith::decisions::context::{SelectOptionsContext, SelectableOption};
                    let options = c
                        .spec
                        .modes
                        .iter()
                        .map(|m| {
                            SelectableOption::with_legality(m.index, m.description.clone(), m.legal)
                                .with_point_cost(m.point_cost)
                                .with_repeatability(c.spec.allow_repeated_modes, None)
                        })
                        .collect();
                    let menu = SelectOptionsContext::new(
                        c.player,
                        c.source,
                        c.spell_name,
                        options,
                        c.spec.min_modes,
                        c.spec.max_modes,
                    );
                    answer!(menu, decide_options, respond_options)
                }
                DecisionContext::HybridChoice(c) => {
                    agent.prompts.count(c.player, "hybrid", true);
                    let choice = c
                        .options
                        .iter()
                        .min_by_key(|o| matches!(o.symbol, ironsmith::mana::ManaSymbol::Life(_)))
                        .ok_or("AI decision pending (hybrid mana)")?;
                    self.runner.respond_options(vec![choice.index]);
                }
                DecisionContext::Distribute(c) => {
                    if let Some(prompt) = self
                        .runner
                        .current_combat_damage_assignment_prompt(&self.game)
                    {
                        agent.prompts.count(c.player, "combat_split", false);
                        if agent.scratch[c.player.index()] {
                            use crate::port::Item;
                            let targets: Vec<_> = c.targets.iter().map(|t| t.target).collect();
                            let mut choices = vec![Vec::new()];
                            for (i, &target) in targets.iter().enumerate() {
                                let mut extended = vec![];
                                for partial in choices {
                                    let left =
                                        c.total - partial.iter().map(|&(_, n)| n).sum::<u32>();
                                    let min = if i + 1 == targets.len() { left } else { 0 };
                                    for n in min..=left {
                                        let mut v = partial.clone();
                                        v.push((target, n));
                                        extended.push(v);
                                        if extended.len() > 65536 {
                                            return Err("damage menu limit".into());
                                        }
                                    }
                                }
                                choices = extended;
                            }
                            choices.retain(|v| prompt.validate(&self.game, v).is_ok());
                            if choices.is_empty() {
                                return Err("no valid damage assignment".into());
                            }
                            for i in 0..targets.len() {
                                let mut items = vec![];
                                for v in &choices {
                                    let item = Item::Number(v[i].1);
                                    if !items.contains(&item) {
                                        items.push(item);
                                    }
                                }
                                let target = match targets[i] {
                                    ironsmith::game_state::Target::Object(id) => Some(id),
                                    _ => None,
                                };
                                let k = agent.scratch_port.as_ref().unwrap().pick(
                                    &self.game,
                                    &agent.lists,
                                    c.player,
                                    target,
                                    &items,
                                    0,
                                );
                                choices.retain(|v| Item::Number(v[i].1) == items[k]);
                            }
                            self.runner
                                .submit_combat_damage_distribution(&self.game, choices.remove(0))?;
                            return Ok(None);
                        }
                        let touch = c.source.is_some_and(|id| {
                            crate::mechanics::has(
                                &self.game,
                                id,
                                ironsmith_core::StaticAbilityId::Deathtouch,
                            )
                        });
                        let proposed = if matches!(agent.seats[c.player.index()], Seat::Forge(_)) {
                            crate::forge::combat_distribution(&self.game, &c)
                                .unwrap_or_else(|| prompt.default_assignment(&self.game))
                        } else {
                            crate::curriculum::split_damage(&self.game, &c, touch)
                        };
                        let chosen = if !c.description.starts_with("Reassign combat damage.")
                            && prompt.validate(&self.game, &proposed).is_ok()
                        {
                            proposed
                        } else {
                            prompt.default_assignment(&self.game)
                        };
                        self.runner
                            .submit_combat_damage_distribution(&self.game, chosen)?;
                    } else {
                        answer!(c, decide_distribute, respond_distribute)
                    }
                }
            },
        }
        Ok(None)
    }
}

pub fn play(
    input: (GameState, crate::interaction::Lists),
    agent: &mut Agent<'_>,
) -> Result<Option<usize>, String> {
    play_with_replay(input, agent, None, None)
}

// Only the offline experiment owns this cache. It never supplies observations
// to the scorer. Restore from a completed turn strictly before the changed prompt.
#[derive(Default)]
pub(crate) struct Replay<'a> {
    turns: Vec<(Duel, Agent<'a>)>,
    seed: Option<u64>,
}
impl Replay<'_> {
    pub(crate) fn prepare(&mut self, seed: u64, probe: u64) {
        if self.seed != Some(seed) || probe == 0 {
            self.turns.clear()
        }
        self.seed = Some(seed);
    }
}

pub(crate) fn play_with_replay<'a>(
    (game, lists): (GameState, crate::interaction::Lists),
    agent: &mut Agent<'a>,
    mut replay: Option<&mut Replay<'a>>,
    mut search: Option<&mut crate::coach::Search<'_>>,
) -> Result<Option<usize>, String> {
    let searches = |s: &Seat<'_>| match s {
        Seat::Network(m) => m.value.is_some() || m.combat.as_ref().is_some_and(|h| h.lookahead),
        _ => false,
    };
    if lists.interactive()
        && (agent.audit || agent.collect_combat || agent.seats.iter().any(searches))
    {
        return Err("full-state search unavailable with hidden instant responses".into());
    }
    agent.lists = lists;
    let mut duel = Duel::new(game);
    let start = duel.game.turn.turn_number;
    // A 60/99-card control mirror may need to draw through both libraries.
    let cap = if agent.prompts.trace {
        2 * (duel.game.players[0].library.len() as u32 + 12)
    } else {
        80
    };
    let probe = agent.prompts.probe;
    if probe > 0
        && let Some(cache) = &replay
        && let Some((state, saved)) = cache
            .turns
            .iter()
            .rev()
            .find(|(_, a)| a.prompts.menus.len() < probe)
    {
        duel = state.clone();
        *agent = saved.clone();
        agent.prompts.probe = probe;
    }
    while duel.game.turn.turn_number - start < cap {
        // Priority may be skipped when both players have no legal responses.
        crate::ramp::observe(agent, &duel.game, duel.game.turn.active_player);
        crate::prison::observe(agent, &duel.game);
        crate::control::observe(agent, &duel.game);
        crate::storm::observe(agent, &duel.game);
        crate::burn::observe(agent, &duel.game);
        crate::faeries::observe(agent, &duel.game);
        crate::grave_plan::observe(agent, &duel.game, duel.game.turn.active_player);
        if duel.turn_steps == 0
            && probe == 0
            && let Some(cache) = replay.as_deref_mut()
            && (duel.game.turn.turn_number - start) % 4 == 0
            && cache.turns.len() < 20
        {
            cache.turns.push((duel.clone(), agent.clone()));
        }
        if matches!(
            duel.runner.state(),
            TurnRunnerState::NextMain | TurnRunnerState::FirstMain
        ) {
            agent.planner.observe(&duel.game, &agent.lists);
        }
        if agent.planner.collect && matches!(duel.runner.state(), TurnRunnerState::EndStep) {
            agent.planner.retention(&duel.game, &agent.lists);
        }
        agent.prompts.snapshot(&duel.game);
        if agent.prompts.strategy && matches!(duel.runner.state(), TurnRunnerState::NextMain) {
            agent.prompts.snapshots.push((
                duel.game.turn.turn_number,
                duel.game.turn.active_player.index(),
                crate::advanced::board(&duel.game),
            ));
        }
        if (agent.practice || agent.collect_combat)
            && matches!(duel.runner.state(), TurnRunnerState::NextMain)
        {
            agent.combat_boards.push((
                duel.game.turn.active_player.index(),
                crate::advanced::board(&duel.game),
            ));
        } else if agent.self_play && matches!(duel.runner.state(), TurnRunnerState::NextMain) {
            agent
                .boards
                .push((duel.game.turn.active_player.index(), features(&duel.game)));
        }
        let result = match search.as_deref_mut() {
            Some(engine) => engine.step(&mut duel, agent),
            None => duel.step(agent, true),
        }?;
        if let Some(result) = result {
            if let Some(port) = agent.scratch_port.as_mut().or(agent.port.as_mut()) {
                port.end = Some((
                    duel.game.turn.turn_number,
                    [duel.game.players[0].life, duel.game.players[1].life],
                ));
            }
            return match result {
                GameResult::Winner(w) => Ok(Some(w.index())),
                GameResult::Draw => Ok(None),
                _ => Err("unexpected partial game".into()),
            };
        }
    }
    Err("turn cap reached, no result recorded".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{deal, deck};
    use ironsmith::Zone;

    #[test]
    fn both_sorceries_resolve_through_engine_priority() {
        let cards = crate::spell_deck(true);
        for (index, damage) in [(21, 2), (29, 3)] {
            for removal in [false, true] {
                let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
                let [a, b] = [0, 1].map(PlayerId::from_index);
                for seat in [a, b] {
                    for _ in 0..3 {
                        game.create_object_from_definition(&cards[0], seat, Zone::Library);
                    }
                }
                for _ in 0..2 {
                    game.create_object_from_definition(&cards[0], a, Zone::Battlefield);
                }
                game.create_object_from_definition(&cards[index], a, Zone::Hand);
                let target = removal
                    .then(|| game.create_object_from_definition(&cards[17], b, Zone::Battlefield));
                let mut agent = Agent::new([Seat::Teacher; 2], 1, true);
                agent.spells = true;
                let mut duel = Duel::new(game);
                let turn = duel.game.turn.turn_number;
                while duel.game.turn.turn_number == turn {
                    assert!(duel.step(&mut agent, true).unwrap().is_none());
                }
                if let Some(id) = target {
                    assert!(!duel.game.battlefield.contains(&id));
                    assert_eq!(duel.game.players[1].life, 20);
                } else {
                    assert_eq!(duel.game.players[1].life, 20 - damage);
                }
                assert_eq!(agent.targets[0][removal as usize], 1);
            }
        }
    }

    #[test]
    fn hidden_cards_do_not_affect_the_value_input() {
        let cards = deck(true);
        let view = |index: usize| {
            let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
            let player = PlayerId::from_index(1);
            game.create_object_from_definition(&cards[index], player, Zone::Hand);
            game.create_object_from_definition(&cards[index], player, Zone::Library);
            game.create_object_from_definition(&cards[17], player, Zone::Battlefield);
            let from_a = features(&game);
            game.turn.active_player = player;
            let from_b = features(&game);
            assert_eq!(from_a[..10], from_b[10..]);
            assert_eq!(from_a[10..], from_b[..10]);
            assert!(from_a[14] > 0.);
            from_a
        };
        assert_eq!(view(0), view(39));
    }

    #[test]
    fn driver_matches_the_synchronous_engine_and_records_postcombat_only() {
        let decks = [deck(true), deck(false)];
        let (mut direct, lists) = deal(1, &decks);
        let mut teacher = Agent::new([Seat::Teacher; 2], 1, true);
        teacher.lists = lists;
        let mut queue = TriggerQueue::new();
        let mut combat = ironsmith::CombatState::default();
        let mut expected = None;
        for _ in 0..80 {
            match ironsmith::engine::prelude::execute_turn_with(
                &mut direct,
                &mut combat,
                &mut queue,
                &mut teacher,
            )
            .unwrap()
            {
                ExecutionProgress::Complete(()) => direct.next_turn(),
                ExecutionProgress::GameOver(GameResult::Winner(w)) => {
                    expected = Some(w.index());
                    break;
                }
                _ => panic!("expected a decisive fixture game"),
            }
        }
        assert!(expected.is_some());
        let mut actual = Agent::new([Seat::Teacher; 2], 1, true);
        // The teacher ignores exploration, so enabling the value recorder
        // must leave the synchronous game's decisions unchanged.
        actual.self_play = true;
        let end = play(deal(1, &decks), &mut actual).unwrap();
        assert_eq!(end, expected);
        assert_eq!(actual.samples, teacher.samples);
        assert!(!actual.boards.is_empty());
        for (turn, (active, row)) in actual.boards.iter().enumerate() {
            assert_eq!(*active, turn % 2);
            assert!(row[0] > 0. && row[10] > 0., "no terminal snapshots");
        }
    }
    fn mock_network(search: bool) -> crate::policy::Model {
        use crate::{
            advanced::{ATTACK_SCHEMA, STUDENT_SCHEMA, VALUE_SCHEMA},
            policy::SPELL_SCHEMA,
        };
        use serde_json::json;
        let net = |schema: &str, n: usize| json!({"schema":schema,"input":vec![vec![0.;n];32],"bias":([0.;32]),"output":([0.;32]),"checks":[[vec![0.;n],0.]]});
        let mut data = net(SPELL_SCHEMA, 28);
        data["plans"] = net(crate::joint::SCHEMA, 32);
        data["mechanics"] = net(crate::curriculum::SCHEMA, 24);
        data["combat"] = json!({"planner":net(ATTACK_SCHEMA,69),"evaluator":net(VALUE_SCHEMA,44),"lookahead":search});
        if !search {
            data["combat"]["student"] = net(STUDENT_SCHEMA, 44);
            data["combat"]["interaction"] = json!("open-lists-v1");
        }
        crate::policy::Model::parse(&data).unwrap()
    }

    #[test]
    fn timed_policy_can_hold_a_real_answer_or_bluff_without_reading_hidden_cards() {
        use crate::{
            interaction::{Lists, deck},
            reserve::{self, Timing},
        };
        use ironsmith::{CastingMethod, decision::LegalAction, game_state::Phase};
        use serde_json::json;
        let run = |spell: bool, hidden: usize, value: f32| {
            let mut model = mock_network(false);
            let net = |schema: &str, n: usize, score: f32| {
                let mut output = [0.; 32];
                output[0] = score;
                json!({"schema":schema,"input":vec![vec![0.;n];32],"bias":([1.;32]),"output":output,"checks":[[vec![0.;n],score]]})
            };
            let timing = Timing::parse(&json!({"mana":net(reserve::MANA_SCHEMA,22,value),"exposure":net(reserve::RISK_SCHEMA,56,0.)})).unwrap();
            let mut row = vec![0.; 56];
            row[55] = 1.;
            assert_eq!(timing.score(&row), 1.);
            model.combat.as_mut().unwrap().timing = Some(timing);
            let cards = deck(true);
            let lists = Lists::new([&cards, &cards]);
            let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
            let [a, b] = [0, 1].map(PlayerId::from_index);
            g.turn.phase = Phase::NextMain;
            for _ in 0..2 {
                g.create_object_from_definition(&cards[0], a, Zone::Battlefield);
            }
            let id = g.create_object_from_definition(&cards[24], a, Zone::Hand);
            if spell {
                g.create_object_from_definition(&cards[39], a, Zone::Hand);
            }
            g.create_object_from_definition(&cards[20], b, Zone::Battlefield);
            for i in [22, 39] {
                g.create_object_from_definition(
                    &cards[i],
                    b,
                    if hidden == i {
                        Zone::Hand
                    } else {
                        Zone::Library
                    },
                );
            }
            let mut agent = Agent::predictor(&model, &lists);
            assert!(!reserve::delay(
                &mut agent,
                &g,
                0,
                &LegalAction::PassPriority
            ));
            let cast = LegalAction::CastSpell {
                spell_id: id,
                from_zone: Zone::Hand,
                casting_method: CastingMethod::Normal,
            };
            let hold = reserve::delay(&mut agent, &g, 0, &cast);
            (hold, agent.signals[0])
        };
        assert_eq!(run(false, 22, 0.), (false, false));
        assert_eq!(run(false, 22, 4.), (true, true));
        assert_eq!(run(false, 39, 4.), (true, true));
        assert_eq!(run(true, 39, 4.), (true, false));
    }

    #[test]
    fn swapping_hidden_cards_preserves_attack_but_changing_public_list_can_change_it() {
        use crate::interaction::{Belief, Lists, deck};
        let model = mock_network(false);
        let cards = deck(true);
        let choose = |hidden: [usize; 3]| {
            let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
            let [a, b] = [0, 1].map(PlayerId::from_index);
            g.players[1].life = 2;
            let id = g.create_object_from_definition(&cards[23], a, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            for _ in 0..2 {
                g.create_object_from_definition(&cards[0], b, Zone::Battlefield);
            }
            let extras = hidden.map(|i| cards[i].clone());
            g.create_object_from_definition(&extras[0], b, Zone::Hand);
            for card in &extras[1..] {
                g.create_object_from_definition(card, b, Zone::Library);
            }
            let their = [vec![cards[0].clone(); 2], extras.to_vec()].concat();
            let lists = Lists::new([&cards[23..24], &their]);
            let mut agent = Agent::predictor(&model, &lists);
            let belief = Belief::new(&g, &lists, a);
            let DecisionContext::Attackers(ctx) =
                ironsmith::get_declare_attackers_decision(&g, &Default::default())
            else {
                panic!()
            };
            assert_eq!(ctx.attacker_options.len(), 1);
            let duel = Duel::new(g);
            let pick = duel.attack_menu(&mut agent, &ctx, vec![], &model).unwrap();
            (belief, pick.len(), agent.events)
        };
        // One removal spell somewhere in hand or library. Swap its location.
        let first = choose([39, 23, 25]);
        assert_eq!(first, choose([23, 39, 25]));
        assert_eq!(first, choose([23, 25, 39]));
        assert_eq!(first.1, 1);
        // With only removal left, passing keeps the incumbent bonus.
        let certain = choose([39, 39, 39]);
        assert_eq!(certain.0.probabilities, [0., 0., 1., 0.]);
        assert_eq!(certain.1, 0);
    }

    #[test]
    fn interactive_decks_reject_full_state_previews_for_either_seat() {
        let decks = [
            crate::interaction::deck(true),
            crate::interaction::deck(false),
        ];
        let model = mock_network(true);
        for seat in 0..2 {
            let mut seats = [Seat::Teacher; 2];
            seats[seat] = Seat::Network(&model);
            let mut agent = Agent::new(seats, 1, false);
            assert!(
                play(deal(1, &decks), &mut agent)
                    .unwrap_err()
                    .contains("hidden instant")
            );
        }
    }

    fn exchange(block: bool, pump: bool, burn: bool) -> (GameState, [crate::mechanics::Counts; 2]) {
        battle(block, pump, burn, false)
    }

    fn battle(
        block: bool,
        pump: bool,
        burn: bool,
        trample: bool,
    ) -> (GameState, [crate::mechanics::Counts; 2]) {
        let cards = crate::interaction::deck(true);
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let [a, b] = [0, 1].map(PlayerId::from_index);
        for seat in [a, b] {
            for _ in 0..3 {
                g.create_object_from_definition(&cards[0], seat, Zone::Library);
            }
            for _ in 0..2 {
                g.create_object_from_definition(&cards[0], seat, Zone::Battlefield);
            }
        }
        let attacker = if trample {
            crate::curriculum::creature("Charger", (4, 3)).trample()
        } else {
            crate::curriculum::creature("Scout", (2, 2))
        };
        let card =
            crate::curriculum::creature("Guard", if trample { (3, 2) } else { (2, 2) }).build();
        let id = g.create_object_from_definition(&attacker.build(), a, Zone::Battlefield);
        g.remove_summoning_sickness(id);
        if block {
            g.create_object_from_definition(&card, b, Zone::Battlefield);
        }
        if pump {
            g.create_object_from_definition(&cards[22], if trample { b } else { a }, Zone::Hand);
        }
        if burn {
            g.create_object_from_definition(&cards[39], b, Zone::Hand);
        }
        let mut agent = Agent::new([Seat::Teacher; 2], 1, false);
        agent.lists = crate::interaction::Lists::new([&cards, &cards]);
        let mut duel = Duel::new(g);
        let start = duel.game.turn.turn_number;
        while duel.game.turn.turn_number == start {
            assert!(duel.step(&mut agent, true).unwrap().is_none());
        }
        assert!(agent.pending_instant.iter().all(Option::is_none));
        assert!(duel.game.stack.is_empty());
        if !trample && duel.game.battlefield.contains(&id) {
            assert_eq!(duel.game.calculated_power(id), Some(2));
            assert_eq!(duel.game.calculated_toughness(id), Some(2));
        }
        (duel.game, agent.events)
    }
    #[test]
    fn trample_uses_pumped_blocker_toughness() {
        let (control, _) = battle(true, false, false, true);
        assert_eq!(control.players[1].life, 18);
        let (g, e) = battle(true, true, false, true);
        assert_eq!(e[1]["combat_trick"], 1);
        assert_eq!(g.players[1].life, 20);
        assert_eq!(g.battlefield.len(), 5);
    }
    #[test]
    fn pump_after_blocks_wins_trade_then_expires() {
        let (control, _) = exchange(true, false, false);
        assert_eq!(control.players[0].graveyard.len(), 1);
        let (g, e) = exchange(true, true, false);
        assert_eq!(e[0]["combat_trick"], 1);
        assert_eq!(g.players[0].graveyard.len(), 1);
        assert_eq!(g.players[1].graveyard.len(), 1);
        assert_eq!(g.players[1].life, 20);
        assert_eq!(g.battlefield.len(), 5);
    }
    #[test]
    fn pump_responds_to_lethal_damage() {
        let (control, _) = exchange(false, false, true);
        assert_eq!(control.players[1].life, 20);
        assert_eq!(control.battlefield.len(), 4);
        let (g, e) = exchange(false, true, true);
        assert_eq!(e[0]["save_response"], 1);
        assert_eq!(e[1]["combat_removal"], 1);
        assert_eq!(g.players[1].life, 15);
        assert_eq!(g.battlefield.len(), 5);
    }
    #[test]
    fn removal_in_response_denies_pump() {
        let (g, e) = exchange(true, true, true);
        assert_eq!(e[1]["removal_response"], 1);
        assert_eq!(e[0]["combat_trick"], 1);
        assert_eq!(g.players[0].graveyard.len(), 2);
        assert_eq!(g.players[1].graveyard.len(), 1);
        assert_eq!(g.battlefield.len(), 5);
        assert_eq!(g.players[1].life, 20);
    }
}

#[cfg(test)]
mod prompt_games {
    use super::*;
    use ironsmith::Zone;

    #[test]
    fn compiler_prompts_resolve_in_live_turns() {
        let cards = crate::spell_deck(true);
        for (name, rules) in [
            ("Dismiss", "Destroy target creature."),
            ("Twofold", "Destroy two target creatures."),
            (
                "Forking Path",
                "Choose one —\n• Draw a card.\n• Tap target creature.",
            ),
            ("Hindsight", "Scry 2. Draw a card."),
            ("Hollow", "Target opponent discards two cards."),
            ("Hybrid Study", "Draw a card."),
            ("Optional Study", "You may draw a card."),
            ("Increment", "Proliferate."),
        ] {
            let cost = if name == "Hybrid Study" {
                "{G/U}"
            } else {
                "{1}"
            };
            let d = ironsmith_compiler_runtime::compile_to_runtime_definition(
                name,
                &format!("Mana cost: {cost}\nType: Sorcery\n{rules}"),
                false,
            )
            .unwrap();
            assert!(
                !ironsmith::cards::generated_definition_has_unimplemented_content(&d),
                "{name}"
            );
            let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
            let [a, b] = [0, 1].map(PlayerId::from_index);
            for _ in 0..6 {
                g.create_object_from_definition(&cards[0], a, Zone::Library);
            }
            for _ in 0..2 {
                g.create_object_from_definition(&cards[17], b, Zone::Battlefield);
                g.create_object_from_definition(&cards[17], b, Zone::Hand);
            }
            g.create_object_from_definition(&cards[0], a, Zone::Battlefield);
            g.create_object_from_definition(&d, a, Zone::Hand);
            let mut agent = Agent::new([Seat::Teacher; 2], 0, false);
            let mut mine = vec![cards[0].clone(); 7];
            mine.push(d);
            agent.lists = crate::interaction::Lists::new([&mine, &vec![cards[17].clone(); 4]]);
            let mut duel = Duel::new(g);
            let turn = duel.game.turn.turn_number;
            while duel.game.turn.turn_number == turn {
                assert!(duel.step(&mut agent, true).unwrap().is_none(), "{name}");
            }
            let g = duel.game;
            assert_eq!(g.players[0].graveyard.len(), 1, "{name}");
            match name {
                "Dismiss" => assert_eq!(g.players[1].graveyard.len(), 1),
                "Twofold" => assert_eq!(g.players[1].graveyard.len(), 2),
                "Hollow" => assert_eq!(g.players[1].hand.len(), 0),
                "Optional Study" | "Increment" => {
                    assert_eq!(g.players[0].library.len(), 6, "{name}")
                }
                _ => assert_eq!(g.players[0].library.len(), 5, "{name}"),
            }
        }
    }
}
