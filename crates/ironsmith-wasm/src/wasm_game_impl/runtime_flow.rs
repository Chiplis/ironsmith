fn runtime_execution_error(message: &str) -> JsValue {
    #[cfg(target_arch = "wasm32")]
    {
        JsValue::from_str(message)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = message;
        JsValue::NULL
    }
}

// Keep the runner error path available to the native host as well as WASM;
// native callers inspect Result while JS callers receive the original message.
fn runner_execution_error(error: ironsmith::game_loop::GameLoopError) -> JsValue {
    #[cfg(target_arch = "wasm32")]
    { JsValue::from_str(&error.to_string()) }
    #[cfg(not(target_arch = "wasm32"))]
    { let _ = error; JsValue::NULL }
}

// Counter quantities are sparse: aggregate limits do not depend on pointer
// width, and the selected kind order reaches the owning executor unchanged.
fn validate_counter_allocations(
    ctx: &ironsmith::decisions::context::CountersContext,
    allocations: &[CounterAllocation],
) -> Result<Vec<(ironsmith::object::CounterType, u32)>, String> {
    let mut seen = HashSet::new();
    let mut total = 0u64;
    let mut selected = Vec::new();
    for allocation in allocations {
        if !seen.insert(allocation.index) {
            return Err(format!("duplicate counter allocation index {}", allocation.index));
        }
        let (kind, available) = ctx.available_counters.get(allocation.index).copied()
            .ok_or_else(|| format!("counter allocation index {} is out of range", allocation.index))?;
        if allocation.count > available {
            return Err(format!("cannot remove {} {} counters; only {available} available", allocation.count, kind.description()));
        }
        total = total.checked_add(u64::from(allocation.count))
            .ok_or_else(|| "counter allocation aggregate overflow".to_string())?;
        if allocation.count > 0 { selected.push((kind, allocation.count)); }
    }
    if total < ctx.min_total || total > ctx.max_total {
        return Err(format!("counter allocation total {total} must be between {} and {}",ctx.min_total,ctx.max_total));
    }
    Ok(selected)
}

// Runner replay and ordinary effect replay share the same option contract.
// Counts are mode points for weighted decisions; repeating a nonrepeatable
// option must never stand in for selecting another legal mode.
pub(super) fn validate_replay_option_selection(
    ctx: &ironsmith::decisions::context::SelectOptionsContext,
    selected: &[usize],
) -> Result<(), String> {
    let mut counts = HashMap::<usize, usize>::new();
    let mut total = 0usize;
    for index in selected {
        let option = ctx
            .options
            .iter()
            .find(|option| option.index == *index && option.legal)
            .ok_or_else(|| format!("option index {index} is not legal"))?;
        let count = counts.entry(*index).or_default();
        *count += 1;
        let limit = if option.repeatable {
            option
                .max_count
                .map(|limit| limit as usize)
                .unwrap_or(usize::MAX)
        } else {
            1
        };
        if *count > limit {
            return Err(format!(
                "option index {index} may be selected at most {limit} time(s)"
            ));
        }
        total = total.saturating_add(option.point_cost.max(1) as usize);
    }
    if total < ctx.min || total > ctx.max {
        return Err(format!(
            "must select {}..={} option point(s), got {total}",
            ctx.min, ctx.max
        ));
    }
    Ok(())
}

impl WasmGame {
    fn prune_grand_melee_host_lanes(&mut self) {
        let live_markers = self
            .game
            .grand_melee_marker_views()
            .into_iter()
            .map(|marker| marker.number)
            .collect::<HashSet<_>>();
        self.grand_melee_host_lanes
            .retain(|marker, _| live_markers.contains(marker));
    }

    fn activate_grand_melee_host_lane(&mut self, marker: u32) {
        if let Some(lane) = self.grand_melee_host_lanes.remove(&marker) {
            self.runner = lane.runner;
            self.runner_awaiting_priority = lane.runner_awaiting_priority;
            self.trigger_queue = lane.trigger_queue;
            self.priority_state = lane.priority_state;
        } else {
            self.runner = Some(ironsmith::turn_runner::TurnRunner::new());
            self.runner_awaiting_priority = false;
            self.trigger_queue = TriggerQueue::new();
            self.priority_state =
                PriorityLoopState::new(self.game.priority_players_for_current_turn().len());
        }
        self.runner_pending_decision = false;
        self.priority_epoch_checkpoint = None;
        self.priority_epoch_has_undoable_action = false;
        self.priority_epoch_undo_locked_by_mana = false;
        self.priority_epoch_undo_locked_by_disclosure = false;
        self.priority_epoch_undo_land_stable_id = None;
    }

    /// Choose the Grand Melee turn/stack lane for a player who is eligible to
    /// receive priority there (CR 807.5a-b).
    pub(super) fn select_grand_melee_stack_lane(
        &mut self,
        player_index: u8,
        marker: u32,
    ) -> Result<(), JsValue> {
        if self.pending_decision.is_some()
            || self.pending_replay_action.is_some()
            || self.pending_live_continuation.is_some()
        {
            return Err(JsValue::from_str(
                "finish the pending decision before selecting another Grand Melee stack",
            ));
        }
        let current = self
            .game
            .grand_melee()
            .map(|state| state.focused_marker())
            .ok_or_else(|| JsValue::from_str("Grand Melee is not enabled"))?;
        if current == marker {
            return Ok(());
        }
        self.grand_melee_host_lanes.insert(
            current,
            GrandMeleeHostLane {
                runner: self.runner.clone(),
                runner_awaiting_priority: self.runner_awaiting_priority,
                trigger_queue: self.trigger_queue.clone(),
                priority_state: self.priority_state.clone(),
            },
        );
        self.game
            .select_grand_melee_stack_for_player(PlayerId::from_index(player_index), marker)
            .map_err(|error| JsValue::from_str(&error))?;
        self.activate_grand_melee_host_lane(marker);
        Ok(())
    }

    /// Record a terminal result and apply the one-time rules consequences that
    /// belong to that result, including CR 407.2 ante ownership transfer.
    pub(super) fn record_game_result(&mut self, result: GameResult) {
        if let GameResult::Winner(winner) = result {
            self.game.finalize_ante_ownership(winner);
        }
        self.game.reveal_face_down_objects_at_game_end();
        self.game_over = Some(result);
    }

    fn recompute_ui_decision(&mut self) -> Result<(), JsValue> {
        self.pending_puzzle_start = false;
        self.pending_decision = None;
        self.pending_replay_action = None;
        self.pending_action_checkpoint = None;
        self.pending_live_action_root = None;
        self.pending_live_continuation = None;
        self.priority_state.pending_continuation = None;
        self.clear_stale_decision_views();
        if self.game_over.is_some() {
            return Ok(());
        }
        self.advance_until_decision()
    }

    fn clear_stale_decision_views(&mut self) {
        self.priority_epoch_checkpoint = None;
        self.priority_epoch_has_undoable_action = false;
        self.priority_epoch_undo_locked_by_mana = false;
        self.priority_epoch_undo_locked_by_disclosure = false;
        self.priority_epoch_undo_land_stable_id = None;
        self.active_viewed_cards = None;
        self.pending_decision_game = None;
        self.active_audit_viewed_cards.clear();
        self.clear_active_resolving_stack_object();
    }

    fn live_action_error_checkpoint(
        &self,
        local_action_checkpoint: Option<&ReplayCheckpoint>,
    ) -> Option<ReplayCheckpoint> {
        self.pending_action_checkpoint
            .as_ref()
            .or(local_action_checkpoint)
            .cloned()
    }

    fn restore_live_action_chain_to_checkpoint(
        &mut self,
        checkpoint: ReplayCheckpoint,
    ) -> Result<(), JsValue> {
        self.restore_replay_checkpoint(&checkpoint);
        self.pending_decision = None;
        self.pending_replay_action = None;
        self.pending_action_checkpoint = None;
        self.pending_live_action_root = None;
        self.pending_live_continuation = None;
        self.priority_state.pending_continuation = None;
        self.active_viewed_cards = None;
        self.pending_decision_game = None;
        self.active_audit_viewed_cards.clear();
        self.clear_active_resolving_stack_object();
        self.advance_until_decision()?;
        Ok(())
    }

    fn rollback_live_action_chain_to_checkpoint(
        &mut self,
        mut checkpoint: ReplayCheckpoint,
        error: &ironsmith::game_loop::GameLoopError,
        disclosed_game: &GameState,
    ) -> Result<JsValue, JsValue> {
        if self.payment_disclosure.is_some() {
            // An impossible rules payment is an accepted rollback on every
            // peer. Only an execution fault needs the exact-command retry.
            if !matches!(error, ironsmith::game_loop::GameLoopError::ActionCancelled(_)) {
                return Err(payment_disclosure_error("committed disclosure payment failed; resume the retained command instead of undoing its announcement"));
            }
            self.retain_payment_disclosure_in_checkpoint(&mut checkpoint, disclosed_game);
            self.finish_payment_disclosure();
        }
        let crypto_before = self.pending_crypto_audit_before.take();
        if self.priority_state.pending_exile_face_down.is_some()
            || self.priority_state.declared_exile_face_down.is_some() {
            return Err(payment_disclosure_error("face-down declaration failed; resume its accepted declaration or cancel"));
        }
        self.restore_live_action_chain_to_checkpoint(checkpoint)?;
        self.pending_crypto_audit_before = crypto_before;
        self.snapshot()
    }

    pub(super) fn should_auto_resolve_cleanup_discard(&self, ctx: &DecisionContext) -> bool {
        if !self.auto_cleanup_discard {
            return false;
        }
        let DecisionContext::SelectObjects(obj) = ctx else {
            return false;
        };
        self.game.turn.step == Some(ironsmith::game_state::Step::Cleanup)
            && obj.min > 0
            && self.game.controlling_player_for(obj.player) != self.perspective
            && !self
                .runner
                .as_ref()
                .is_some_and(|runner| runner.has_pending_replay_choice())
    }

    /// Publish one `advance_until_decision` pass: to the single "last" slot the
    /// existing readers use, and to the per-dispatch list that lets a caller
    /// account for a dispatch that advanced more than once.
    ///
    /// The list is capped because advances also happen outside a dispatch —
    /// `advance_phase` during an auto-advance run, pregame setup — and only a
    /// dispatch clears it. At the cap the list stops growing and its length
    /// saturates, so a reader summing it gets a lower bound rather than an
    /// unbounded buffer. A dispatch that needs more than this many passes has
    /// already said what it needed to say.
    fn record_advance_until_decision_perf(&mut self, perf: AdvanceUntilDecisionPerfMetrics) {
        const MAX_RECORDED_ADVANCES: usize = 256;
        if self.dispatch_advance_until_decision_perfs.len() < MAX_RECORDED_ADVANCES {
            self.dispatch_advance_until_decision_perfs.push(perf.clone());
        }
        self.last_advance_until_decision_perf = Some(perf);
    }

    pub(super) fn advance_until_decision(&mut self) -> Result<(), JsValue> {
        use ironsmith::turn_runner::TurnAction;

        let total_started_at = PerfTimer::start();
        let mut perf = AdvanceUntilDecisionPerfMetrics::default();
        self.last_advance_until_decision_perf = None;

        self.restore_subgame_host_if_resumed();
        self.initialize_subgame_pregame_if_pending();
        self.initialize_restart_pregame_if_pending();
        self.prune_grand_melee_host_lanes();

        if self.pregame.is_some() {
            for _ in 0..64 {
                perf.iterations += 1;
                let normalize_started_at = PerfTimer::start();
                self.normalize_pregame_state()?;
                perf.pregame_normalize_ms += normalize_started_at.elapsed_ms();
                let build_started_at = PerfTimer::start();
                if let Some(ctx) = self.build_pregame_decision()? {
                    perf.pregame_decision_build_ms += build_started_at.elapsed_ms();
                    self.pending_decision = Some(ctx);
                    self.runner_pending_decision = false;
                    perf.total_ms = total_started_at.elapsed_ms();
                    perf.final_outcome = "pregame_decision".to_string();
                    self.record_advance_until_decision_perf(perf);
                    return Ok(());
                }
                perf.pregame_decision_build_ms += build_started_at.elapsed_ms();
                if self.pregame.is_none() {
                    break;
                }
            }
        }

        // Lazily create the TurnRunner on first call.
        if self.runner.is_none() {
            self.runner = Some(ironsmith::turn_runner::TurnRunner::new());
            self.runner_awaiting_priority = false;
        }

        for _ in 0..192 {
            perf.iterations += 1;
            // If we're NOT currently inside a priority loop, advance the TurnRunner
            if !self.runner_awaiting_priority {
                let runner_advance_started_at = PerfTimer::start();
                let action = {
                    let runner = self.runner.as_mut().unwrap();
                    runner
                        .advance(&mut self.game, &mut self.trigger_queue)
                        .map_err(runner_execution_error)?
                };
                perf.runner_advance_ms += runner_advance_started_at.elapsed_ms();

                match action {
                    TurnAction::Continue => continue,

                    TurnAction::Decision(ctx) => {
                        self.clear_active_resolving_stack_object();
                        // Auto-resolve cleanup discards when the flag is set.
                        if self.should_auto_resolve_cleanup_discard(&ctx)
                            && let DecisionContext::SelectObjects(ref obj) = ctx
                        {
                            let auto_cleanup_started_at = PerfTimer::start();
                            let mut ids: Vec<_> = obj
                                .candidates
                                .iter()
                                .filter(|c| c.legal)
                                .map(|c| c.id)
                                .collect();
                            self.game.shuffle_slice(&mut ids);
                            ids.truncate(obj.min);
                            self.runner.as_mut().unwrap().respond_discard(ids);
                            perf.auto_cleanup_discard_ms += auto_cleanup_started_at.elapsed_ms();
                            continue;
                        }
                        self.pending_decision = Some(ctx);
                        self.runner_pending_decision = true;
                        perf.total_ms = total_started_at.elapsed_ms();
                        perf.final_outcome = "runner_decision".to_string();
                        self.record_advance_until_decision_perf(perf);
                        return Ok(());
                    }

                    TurnAction::RunPriority => {
                        self.priority_state
                            .reset_for_new_priority_window(&mut self.game);
                        self.runner_awaiting_priority = true;
                        // Fall through to the priority loop below
                    }

                    TurnAction::TurnComplete => {
                        // Check for game over before starting next turn
                        let remaining: Vec<_> = self
                            .game
                            .players
                            .iter()
                            .filter(|p| p.is_in_game())
                            .collect();
                        if remaining.len() <= 1 {
                            let result = if let Some(winner) = remaining.first() {
                                GameResult::Winner(winner.id)
                            } else {
                                GameResult::Draw
                            };
                            self.record_game_result(result);
                            return Ok(());
                        }

                        let completed_grand_melee_marker =
                            self.game.grand_melee().map(|state| state.focused_marker());
                        // Advance to the next turn/selected Grand Melee lane.
                        self.game.next_turn();
                        if let Some(completed) = completed_grand_melee_marker {
                            self.grand_melee_host_lanes.remove(&completed);
                            if let Some(next) =
                                self.game.grand_melee().map(|state| state.focused_marker())
                            {
                                self.activate_grand_melee_host_lane(next);
                            }
                        } else {
                            self.runner = Some(ironsmith::turn_runner::TurnRunner::new());
                            self.runner_awaiting_priority = false;
                        }
                        continue;
                    }

                    TurnAction::GameOver(result) => {
                        self.record_game_result(result);
                        perf.total_ms = total_started_at.elapsed_ms();
                        perf.final_outcome = "runner_game_over".to_string();
                        self.record_advance_until_decision_perf(perf);
                        return Ok(());
                    }
                }
            }

            // We're inside a priority loop - use existing priority mechanism
            if self.priority_epoch_checkpoint.is_none() {
                self.priority_epoch_checkpoint = Some(self.capture_replay_checkpoint());
                self.priority_epoch_has_undoable_action = false;
                self.priority_epoch_undo_locked_by_mana = false;
                self.priority_epoch_undo_locked_by_disclosure = false;
                self.priority_epoch_undo_land_stable_id = None;
            }
            let checkpoint = self.capture_replay_checkpoint();
            let replay_started_at = PerfTimer::start();
            let outcome = self.execute_with_replay(&checkpoint, &ReplayRoot::Advance, &[])?;
            perf.replay_advance_ms += replay_started_at.elapsed_ms();
            perf.replay_execution = self.last_replay_execution_perf.clone();

            match outcome {
                ReplayOutcome::NeedsDecision(ctx) => {
                    self.pending_decision = Some(ctx);
                    self.runner_pending_decision = false;
                    self.pending_replay_action = Some(PendingReplayAction {
                        checkpoint,
                        root: ReplayRoot::Advance,
                        nested_answers: Vec::new(),
                    });
                    perf.total_ms = total_started_at.elapsed_ms();
                    perf.final_outcome = "replay_needs_decision".to_string();
                    self.record_advance_until_decision_perf(perf);
                    return Ok(());
                }
                ReplayOutcome::Complete(progress) => match progress {
                    GameProgress::NeedsDecisionCtx(ctx) => {
                        self.clear_active_resolving_stack_object();
                        self.pending_decision = Some(ctx);
                        self.runner_pending_decision = false;
                        perf.total_ms = total_started_at.elapsed_ms();
                        perf.final_outcome = "progress_needs_decision".to_string();
                        self.record_advance_until_decision_perf(perf);
                        return Ok(());
                    }
                    GameProgress::Continue => {
                        // Priority loop ended - notify runner
                        self.runner.as_mut().unwrap().priority_done();
                        self.runner_awaiting_priority = false;
                        self.pending_action_checkpoint = None;
                        self.priority_epoch_checkpoint = None;
                        self.priority_epoch_has_undoable_action = false;
                        self.priority_epoch_undo_locked_by_mana = false;
                        self.priority_epoch_undo_locked_by_disclosure = false;
                        self.priority_epoch_undo_land_stable_id = None;
                        self.pending_decision = None;
                        self.clear_active_resolving_stack_object();
                        continue;
                    }
                    GameProgress::Suspended(prompt) => return self.apply_progress(GameProgress::Suspended(prompt)),
                    GameProgress::StackResolved => {
                        let resumed_parent = self.restore_subgame_host_if_resumed();
                        let started_child = (!resumed_parent
                            && self.initialize_subgame_pregame_if_pending())
                            || self.initialize_restart_pregame_if_pending();
                        // New priority round after resolution — fresh epoch.
                        self.pending_action_checkpoint = None;
                        self.priority_epoch_checkpoint = None;
                        self.priority_epoch_has_undoable_action = false;
                        self.priority_epoch_undo_locked_by_mana = false;
                        self.priority_epoch_undo_locked_by_disclosure = false;
                        self.priority_epoch_undo_land_stable_id = None;
                        self.clear_active_resolving_stack_object();
                        if started_child {
                            return self.advance_until_decision();
                        }
                        continue;
                    }
                    GameProgress::GameOver(result) => {
                        self.pending_action_checkpoint = None;
                        self.pending_decision = None;
                        self.clear_active_resolving_stack_object();
                        self.record_game_result(result);
                        perf.total_ms = total_started_at.elapsed_ms();
                        perf.final_outcome = "progress_game_over".to_string();
                        self.record_advance_until_decision_perf(perf);
                        return Ok(());
                    }
                },
            }
        }

        perf.total_ms = total_started_at.elapsed_ms();
        perf.final_outcome = "iteration_budget_exceeded".to_string();
        self.record_advance_until_decision_perf(perf);
        Err(JsValue::from_str(
            "advance loop exceeded iteration budget (possible infinite loop)",
        ))
    }

    fn apply_progress(&mut self, progress: GameProgress) -> Result<(), JsValue> {
        match progress {
            GameProgress::Suspended(ironsmith::PendingDecision::Choice(ctx)) => {
                self.pending_decision = Some(*ctx);
                Ok(())
            }
            GameProgress::Suspended(ironsmith::PendingDecision::External) => {
                Err(JsValue::from_str("external input required to resume priority"))
            }
            GameProgress::NeedsDecisionCtx(ctx) => {
                self.clear_active_resolving_stack_object();
                self.pending_decision = Some(ctx);
                Ok(())
            }
            GameProgress::Continue => {
                // Priority loop ended - notify runner and continue
                if self.runner.is_some() {
                    self.runner.as_mut().unwrap().priority_done();
                    self.runner_awaiting_priority = false;
                }
                self.pending_action_checkpoint = None;
                self.priority_epoch_checkpoint = None;
                self.priority_epoch_has_undoable_action = false;
                self.priority_epoch_undo_locked_by_mana = false;
                self.priority_epoch_undo_locked_by_disclosure = false;
                self.priority_epoch_undo_land_stable_id = None;
                self.pending_decision = None;
                self.clear_active_resolving_stack_object();
                self.advance_until_decision()
            }
            GameProgress::GameOver(result) => {
                self.pending_action_checkpoint = None;
                self.pending_decision = None;
                self.clear_active_resolving_stack_object();
                self.record_game_result(result);
                Ok(())
            }
            GameProgress::StackResolved => {
                self.restore_subgame_host_if_resumed();
                self.initialize_subgame_pregame_if_pending();
                self.initialize_restart_pregame_if_pending();
                self.pending_action_checkpoint = None;
                self.priority_epoch_checkpoint = None;
                self.priority_epoch_has_undoable_action = false;
                self.priority_epoch_undo_locked_by_mana = false;
                self.priority_epoch_undo_locked_by_disclosure = false;
                self.priority_epoch_undo_land_stable_id = None;
                self.pending_decision = None;
                self.clear_active_resolving_stack_object();
                self.advance_until_decision()
            }
        }
    }

    /// Handle a response to a TurnRunner-sourced decision.
    fn dispatch_runner_decision(
        &mut self,
        pending_ctx: DecisionContext,
        command: UiCommand,
    ) -> Result<JsValue, JsValue> {
        // The routed dispatcher owns the savepoint for this path, including
        // snapshot construction; avoid taking a second deep checkpoint here.
        self.apply_runner_decision_inner(pending_ctx, command)?;
        self.snapshot()
    }

    /// Apply the same validated runner command without constructing a JS snapshot.
    #[cfg(test)]
    pub(super) fn apply_runner_decision(
        &mut self,
        pending_ctx: DecisionContext,
        command: UiCommand,
    ) -> Result<(), JsValue> {
        let before = RuntimeSavepoint::capture(self);
        let retry_context = pending_ctx.clone();
        let result = self.apply_runner_decision_inner(pending_ctx, command);
        if result.is_err() {
            // Validation in the runner can fail after consuming the response,
            // or after tapping attackers and queueing their triggers. Restore
            // the complete runtime, not just the prompt shown by the UI.
            before.restore(self);
            self.pending_decision = Some(retry_context);
            self.runner_pending_decision = true;
        }
        result
    }

    fn apply_runner_decision_inner(
        &mut self,
        pending_ctx: DecisionContext,
        command: UiCommand,
    ) -> Result<(), JsValue> {
        let _runner = self.runner.as_mut().ok_or_else(|| {
            // Restore decision on structural error so UI can retry.
            self.pending_decision = Some(pending_ctx.clone());
            self.runner_pending_decision = true;
            JsValue::from_str("runner_pending_decision set but no runner present")
        })?;

        let restore_on_err = |this: &mut Self, ctx: DecisionContext, err: JsValue| -> JsValue {
            this.pending_decision = Some(ctx);
            this.runner_pending_decision = true;
            err
        };

        match (&pending_ctx, command) {
            (
                DecisionContext::Attackers(actx),
                UiCommand::DeclareAttackers {
                    declarations,
                    bands,
                },
            ) => {
                let converted = validate_attacker_declarations(actx, &declarations)
                    .map_err(|e| restore_on_err(self, pending_ctx.clone(), e))?;
                let bands = bands
                    .into_iter()
                    .map(|band| band.into_iter().map(ObjectId::from_raw).collect())
                    .collect();
                self.runner
                    .as_mut()
                    .unwrap()
                    .respond_attackers_with_bands(converted, bands);
            }
            (DecisionContext::Blockers(bctx), UiCommand::DeclareBlockers { declarations }) => {
                let player = bctx.player;
                let converted = validate_blocker_declarations(bctx, &declarations)
                    .map_err(|e| restore_on_err(self, pending_ctx.clone(), e))?;
                self.runner
                    .as_mut()
                    .unwrap()
                    .respond_blockers(converted, player);
            }
            (_, command) => {
                let answer = self
                    .command_to_replay_answer(&pending_ctx, command)
                    .map_err(|err| restore_on_err(self, pending_ctx.clone(), err))?;
                let runner = self.runner.as_mut().unwrap();
                match answer {
                    ReplayDecisionAnswer::Boolean(value) => runner.respond_boolean(value),
                    ReplayDecisionAnswer::Number(value) => runner.respond_number(value),
                    ReplayDecisionAnswer::Text(value) => runner.respond_text(value),
                    ReplayDecisionAnswer::Objects(objects) => runner.respond_discard(objects),
                    ReplayDecisionAnswer::Options(options) => runner.respond_options(options),
                    ReplayDecisionAnswer::ManaPayment(response) => {
                        runner.respond_mana_payment(response)
                    }
                    ReplayDecisionAnswer::Targets(targets) => runner.respond_targets(targets),
                    ReplayDecisionAnswer::Order(order) => runner.respond_order(order),
                    ReplayDecisionAnswer::Distribute(distribution) => {
                        if runner.has_pending_replay_choice() {
                            runner.respond_distribute(distribution);
                        } else {
                            runner.submit_combat_damage_distribution(&self.game, distribution)
                                .map_err(|err| restore_on_err(self, pending_ctx.clone(), JsValue::from_str(&err)))?;
                        }
                    }
                    ReplayDecisionAnswer::Colors(colors) => runner.respond_colors(colors),
                    ReplayDecisionAnswer::Counters(counters) => runner.respond_counters(counters),
                    ReplayDecisionAnswer::Partition(partition) => {
                        runner.respond_partition(partition)
                    }
                    ReplayDecisionAnswer::Proliferate(response) => {
                        runner.respond_proliferate(response)
                    }
                    ReplayDecisionAnswer::Priority(action) => runner.respond_priority(action),
                    ReplayDecisionAnswer::Attackers(_) | ReplayDecisionAnswer::Blockers(_) => {
                        return Err(restore_on_err(
                            self,
                            pending_ctx.clone(),
                            JsValue::from_str("unexpected command for runner decision"),
                        ));
                    }
                }
            }
        }

        // The runner is now in a state where advance() will apply the response.
        // We're no longer awaiting priority (runner will handle the next steps).
        self.runner_awaiting_priority = false;
        self.runner_pending_decision = false;
        self.pending_decision = None;
        self.advance_until_decision()
    }

    fn record_completed_live_priority_action_for_undo(
        &mut self,
        action_checkpoint: Option<&ReplayCheckpoint>,
    ) {
        self.finish_payment_disclosure();
        if let Some(root_response) = self.pending_live_action_root.take() {
            self.priority_epoch_has_undoable_action |=
                Self::response_starts_cancelable_action_chain(&root_response);

            if let Some(checkpoint) = self
                .pending_action_checkpoint
                .as_ref()
                .or(action_checkpoint)
            {
                let root = ReplayRoot::Response(root_response);
                if Self::replay_root_has_irreversible_mana_activation(
                    &checkpoint.game,
                    &root,
                ) || self.replay_root_mana_activation_added_to_stack(checkpoint, &root)
                {
                    self.priority_epoch_undo_locked_by_mana = true;
                    self.irreversible_mana_lock_generation += 1;
                }
                self.priority_epoch_undo_land_stable_id =
                    self.committed_undo_land_stable_id(checkpoint, &root);
            }
        }
    }

    pub(super) fn finish_live_priority_dispatch(
        &mut self,
        progress: GameProgress,
        action_checkpoint: Option<ReplayCheckpoint>,
        resolving_checkpoint: Option<ReplayCheckpoint>,
    ) -> Result<JsValue, JsValue> {
        match progress {
            GameProgress::NeedsDecisionCtx(next_ctx) => {
                let action_still_pending = self.priority_action_chain_still_pending();
                let next_is_priority = matches!(next_ctx, DecisionContext::Priority(_));
                if !action_still_pending { self.finish_payment_disclosure(); }
                if !action_still_pending && next_is_priority {
                    // Completing directly into a priority context must retain the
                    // same undo safety checks as the ordinary progress path.
                    self.record_completed_live_priority_action_for_undo(action_checkpoint.as_ref());
                }
                if action_still_pending {
                    self.clear_active_resolving_stack_object();
                } else {
                    self.sync_active_resolving_stack_object(resolving_checkpoint.as_ref());
                }
                if action_still_pending {
                    if let Some(checkpoint) = action_checkpoint {
                        self.pending_action_checkpoint.get_or_insert(checkpoint);
                    }
                } else {
                    self.pending_action_checkpoint = None;
                }

                if !action_still_pending {
                    self.priority_state.pending_continuation = None;
                    self.pending_live_action_root = None;
                    self.pending_replay_action = None;
                    self.pending_live_continuation = if next_is_priority {
                        None
                    } else {
                        Some(LivePriorityContinuation {
                            checkpoint: self
                                .capture_replay_checkpoint_tagged("finish_live_dispatch"),
                            root: PendingPriorityContinuation::ApplyDecisionContext(
                                next_ctx.clone(),
                            ),
                            answers: Vec::new(),
                            speculative_progress: None,
                        })
                    };
                } else if self.decision_uses_live_priority_response(&next_ctx) {
                    self.priority_state.pending_continuation = None;
                    self.pending_live_continuation = None;
                    self.pending_replay_action = None;
                } else {
                    self.priority_state.pending_continuation = None;
                    self.pending_live_continuation = Some(LivePriorityContinuation {
                        checkpoint: self.capture_replay_checkpoint_tagged("finish_live_dispatch"),
                        root: PendingPriorityContinuation::ApplyDecisionContext(next_ctx.clone()),
                        answers: Vec::new(),
                        speculative_progress: None,
                    });
                    self.pending_replay_action = None;
                }
                self.pending_decision = Some(next_ctx);
                self.snapshot()
            }
            progress => {
                self.clear_active_resolving_stack_object();
                self.priority_state.pending_continuation = None;
                self.record_completed_live_priority_action_for_undo(action_checkpoint.as_ref());

                self.pending_action_checkpoint = None;
                self.pending_live_continuation = None;
                self.pending_replay_action = None;
                self.apply_progress(progress)?;
                self.snapshot()
            }
        }
    }

    fn dispatch_live_priority_response(
        &mut self,
        pending_ctx: DecisionContext,
        command: UiCommand,
    ) -> Result<JsValue, JsValue> {
        let dispatch_started_at = PerfTimer::start();
        let mut dispatch_perf = DispatchPerfMetrics {
            command_kind: ui_command_kind(&command).to_string(),
            pending_decision_kind: decision_context_kind(&pending_ctx).to_string(),
            route_kind: "live_priority_response".to_string(),
            ..DispatchPerfMetrics::default()
        };

        let command_to_response_started_at = PerfTimer::start();
        let response = match self.command_to_response(&pending_ctx, command) {
            Ok(response) => response,
            Err(err) => {
                self.pending_decision = Some(pending_ctx);
                dispatch_perf.command_to_response_ms = command_to_response_started_at.elapsed_ms();
                dispatch_perf.outcome_kind = "command_to_response_error".to_string();
                self.store_dispatch_perf(dispatch_started_at, dispatch_perf);
                return Err(err);
            }
        };
        dispatch_perf.command_to_response_ms = command_to_response_started_at.elapsed_ms();

        let should_track_action_checkpoint = self.pending_action_checkpoint.is_none()
            && self.pending_live_action_root.is_none()
            && Self::response_starts_cancelable_action_chain(&response);
        let action_checkpoint_started_at = PerfTimer::start();
        let action_checkpoint =
            should_track_action_checkpoint.then(|| self.capture_replay_checkpoint());
        dispatch_perf.checkpoint_capture_ms += action_checkpoint_started_at.elapsed_ms();
        if should_track_action_checkpoint {
            self.pending_live_action_root = Some(response.clone());
        }

        let step_checkpoint_started_at = PerfTimer::start();
        let step_checkpoint = self.capture_replay_checkpoint_tagged("live_response_dm_capture");
        dispatch_perf.checkpoint_capture_ms += step_checkpoint_started_at.elapsed_ms();
        let carry_viewed_cards = self.active_viewed_cards.clone();
        let mut live_dm = WasmReplayDecisionMaker::new(&[]);
        let execute_started_at = PerfTimer::start();
        let result = apply_priority_response_with_dm(
            &mut self.game,
            &mut self.trigger_queue,
            &mut self.priority_state,
            &response,
            &mut live_dm,
        );
        dispatch_perf.execute_with_replay_ms = execute_started_at.elapsed_ms();
        dispatch_perf.replay_execution = Some(ReplayExecutionPerfMetrics {
            root_kind: "live_priority_response".to_string(),
            root_execution_ms: dispatch_perf.execute_with_replay_ms,
            total_ms: dispatch_perf.execute_with_replay_ms,
            outcome_kind: match &result {
                Ok(GameProgress::NeedsDecisionCtx(_)) => "needs_decision_progress".to_string(),
                Ok(GameProgress::Continue) => "continue_progress".to_string(),
                Ok(GameProgress::Suspended(_)) => "suspended".to_string(),
                Ok(GameProgress::StackResolved) => "stack_resolved_progress".to_string(),
                Ok(GameProgress::GameOver(_)) => "game_over_progress".to_string(),
                Err(_) => "apply_priority_response_error".to_string(),
            },
            progress_kind: result
                .as_ref()
                .ok()
                .map(game_progress_kind)
                .map(str::to_string),
            priority_action: last_priority_action_perf(),
            priority_advance: last_priority_advance_perf(),
            ..ReplayExecutionPerfMetrics::default()
        });
        dispatch_perf.outcome_kind = match &result {
            Ok(GameProgress::NeedsDecisionCtx(_)) => "needs_decision_progress".to_string(),
            Ok(GameProgress::Continue) => "continue_progress".to_string(),
            Ok(GameProgress::Suspended(_)) => "suspended".to_string(),
            Ok(GameProgress::StackResolved) => "stack_resolved_progress".to_string(),
            Ok(GameProgress::GameOver(_)) => "game_over_progress".to_string(),
            Err(_) => "apply_priority_response_error".to_string(),
        };
        self.prompt_follows_action = live_dm.prompt_follows_action;
        let (pending_context, viewed_cards, audit_viewed_cards, pending_game) = live_dm.finish();
        self.pending_decision_game = pending_game;
        self.active_viewed_cards =
            merge_carried_active_viewed_cards(carry_viewed_cards, viewed_cards);
        self.active_audit_viewed_cards = audit_viewed_cards;

        if let Some(next_ctx) = pending_context {
            self.sync_active_resolving_stack_object_for_prompt(Some(&step_checkpoint));
            // An effect choice can outlive the engine's pending activation.
            // Keep the original costs until its live continuation commits so
            // irreversible mana costs are still classified against that state.
            if self.priority_action_chain_still_pending() || self.pending_live_action_root.is_some() {
                if let Some(checkpoint) = action_checkpoint {
                    self.pending_action_checkpoint.get_or_insert(checkpoint);
                }
            } else {
                self.pending_action_checkpoint = None;
            }
            self.priority_state.pending_continuation = None;
            // This prompt was captured inside the decision maker, so its
            // answer must replay that operation. A pending card-cost stage can
            // also contain a nested public reveal; treating that reveal as a
            // fresh CardCostChoice repeats the same cost indefinitely.
            self.pending_live_continuation = Some(LivePriorityContinuation {
                checkpoint: step_checkpoint,
                root: PendingPriorityContinuation::ApplyResponse(response),
                answers: Vec::new(),
                speculative_progress: match (&next_ctx, &result) {
                    (DecisionContext::Boolean(_), Ok(progress)) => Some(progress.clone()),
                    _ => None,
                },
            });
            self.pending_decision = Some(next_ctx);
            dispatch_perf.outcome_kind = "pending_context".to_string();
            return self.finish_dispatch_with_snapshot(dispatch_started_at, dispatch_perf);
        }

        match result {
            Ok(progress) => {
                self.store_dispatch_perf(dispatch_started_at, dispatch_perf);
                self.finish_live_priority_dispatch(
                    progress,
                    action_checkpoint,
                    Some(step_checkpoint),
                )
            }
            Err(err) => {
                if let Some(checkpoint) =
                    self.live_action_error_checkpoint(action_checkpoint.as_ref())
                {
                    if should_track_action_checkpoint {
                        self.pending_live_action_root = None;
                    }
                    dispatch_perf.outcome_kind = "rolled_back_action_error".to_string();
                    self.store_dispatch_perf(dispatch_started_at, dispatch_perf);
                    return self.rollback_live_action_chain_to_checkpoint(
                        checkpoint,
                        &err,
                        &step_checkpoint.game,
                    );
                }
                self.restore_replay_checkpoint(&step_checkpoint);
                if should_track_action_checkpoint {
                    self.pending_live_action_root = None;
                }
                self.pending_decision = Some(pending_ctx);
                self.store_dispatch_perf(dispatch_started_at, dispatch_perf);
                Err(JsValue::from_str(&format!("dispatch failed: {err}")))
            }
        }
    }

    fn dispatch_live_priority_continuation(
        &mut self,
        pending_ctx: DecisionContext,
        command: UiCommand,
    ) -> Result<JsValue, JsValue> {
        let mut continuation = self
            .pending_live_continuation
            .take()
            .ok_or_else(|| runtime_execution_error("no live continuation checkpoint to resume"))?;
        let answer = match self.command_to_replay_answer(&pending_ctx, command) {
            Ok(answer) => answer,
            Err(err) => {
                self.pending_decision = Some(pending_ctx);
                self.pending_live_continuation = Some(continuation);
                return Err(err);
            }
        };
        if matches!(
            (&continuation.root, &pending_ctx, &answer),
            (
                PendingPriorityContinuation::ApplyDecisionContext(DecisionContext::Boolean(_)),
                DecisionContext::Boolean(_),
                ReplayDecisionAnswer::Boolean(false),
            )
        ) && continuation
            .speculative_progress
            .as_ref()
            .is_some_and(|progress| !matches!(progress, GameProgress::NeedsDecisionCtx(_)))
        {
            return self.finish_live_priority_dispatch(
                continuation
                    .speculative_progress
                    .take()
                    .expect("checked speculative progress above"),
                None,
                Some(continuation.checkpoint.clone()),
            );
        }
        continuation.answers.push((pending_ctx.player(), answer));

        // Diagnostic: record whether checkpoint has pending_activation before restore
        let checkpoint_diag_tag = continuation.checkpoint.diag_tag;
        let checkpoint_has_pa = continuation
            .checkpoint
            .priority_state
            .pending_activation
            .is_some();
        let checkpoint_pa_debug = continuation
            .checkpoint
            .priority_state
            .pending_activation
            .as_ref()
            .map(|p| {
                format!(
                    "stage={}, staged_remove={}, remaining_costs={}",
                    p.stage,
                    p.pending_remove_counters_among.is_some(),
                    p.remaining_cost_steps.len()
                )
            });
        let live_pa_before = self.priority_state.pending_activation.is_some();

        let pending_crypto_audit_before = self.pending_crypto_audit_before.take();
        let carry_viewed_cards = self.active_viewed_cards.clone();
        self.restore_replay_checkpoint(&continuation.checkpoint);
        self.pending_crypto_audit_before = pending_crypto_audit_before;
        self.priority_state.pending_continuation = None;

        let live_pa_after = self.priority_state.pending_activation.is_some();
        let mut live_dm = WasmReplayDecisionMaker::from_continuation(&continuation);
        let result = match &continuation.root {
            PendingPriorityContinuation::ApplyResponse(response) => {
                apply_priority_response_with_dm(
                    &mut self.game,
                    &mut self.trigger_queue,
                    &mut self.priority_state,
                    response,
                    &mut live_dm,
                )
            }
            PendingPriorityContinuation::ApplyDecisionContext(ctx) => {
                apply_decision_context_with_dm(
                    &mut self.game,
                    &mut self.trigger_queue,
                    &mut self.priority_state,
                    ctx,
                    &mut live_dm,
                )
            }
        };
        self.prompt_follows_action = live_dm.prompt_follows_action;
        let (pending_context, viewed_cards, audit_viewed_cards, pending_game) = live_dm.finish();
        self.pending_decision_game = pending_game;
        self.active_viewed_cards =
            merge_carried_active_viewed_cards(carry_viewed_cards, viewed_cards);
        self.active_audit_viewed_cards = audit_viewed_cards;

        if let Some(next_ctx) = pending_context {
            self.sync_active_resolving_stack_object_for_prompt(Some(&continuation.checkpoint));
            self.priority_state.pending_continuation = None;
            continuation.checkpoint.diag_tag = "continuation_dm_capture";
            continuation.speculative_progress = match (&next_ctx, &result) {
                (DecisionContext::Boolean(_), Ok(progress)) => Some(progress.clone()),
                _ => None,
            };
            self.pending_live_continuation = Some(continuation);
            self.pending_decision = Some(next_ctx);
            return self.snapshot();
        }

        match result {
            Ok(progress) => self.finish_live_priority_dispatch(
                progress,
                None,
                Some(continuation.checkpoint.clone()),
            ),
            Err(err) => {
                if let Some(checkpoint) = self.live_action_error_checkpoint(None) {
                    return self.rollback_live_action_chain_to_checkpoint(
                        checkpoint,
                        &err,
                        &continuation.checkpoint.game,
                    );
                }
                self.restore_replay_checkpoint(&continuation.checkpoint);
                self.priority_state.pending_continuation = None;
                self.pending_live_continuation = Some(continuation);
                self.pending_decision = Some(pending_ctx);
                Err(runtime_execution_error(&format!(
                    "dispatch failed: {err} [diag: tag={checkpoint_diag_tag}, checkpoint_has_pa={checkpoint_has_pa}, \
                     checkpoint_pa={checkpoint_pa_debug:?}, \
                     live_pa_before={live_pa_before}, live_pa_after={live_pa_after}]"
                )))
            }
        }
    }

    fn refresh_live_continuation(&mut self) -> Result<JsValue, JsValue> {
        let mut continuation = self
            .pending_live_continuation
            .take()
            .ok_or_else(|| JsValue::from_str("no live continuation checkpoint to refresh"))?;
        continuation.speculative_progress = None;
        let pending_ctx = self.pending_decision.clone();
        let pending_crypto_audit_before = self.pending_crypto_audit_before.take();
        let carry_viewed_cards = self.active_viewed_cards.clone();
        self.restore_replay_checkpoint(&continuation.checkpoint);
        self.pending_crypto_audit_before = pending_crypto_audit_before;
        self.priority_state.pending_continuation = None;

        let mut live_dm = WasmReplayDecisionMaker::from_continuation(&continuation);
        let result = match &continuation.root {
            PendingPriorityContinuation::ApplyResponse(response) => {
                apply_priority_response_with_dm(
                    &mut self.game,
                    &mut self.trigger_queue,
                    &mut self.priority_state,
                    response,
                    &mut live_dm,
                )
            }
            PendingPriorityContinuation::ApplyDecisionContext(ctx) => {
                apply_decision_context_with_dm(
                    &mut self.game,
                    &mut self.trigger_queue,
                    &mut self.priority_state,
                    ctx,
                    &mut live_dm,
                )
            }
        };
        self.prompt_follows_action = live_dm.prompt_follows_action;
        let (pending_context, viewed_cards, audit_viewed_cards, pending_game) = live_dm.finish();
        self.pending_decision_game = pending_game;
        self.active_viewed_cards =
            merge_carried_active_viewed_cards(carry_viewed_cards, viewed_cards);
        self.active_audit_viewed_cards = audit_viewed_cards;

        if let Some(next_ctx) = pending_context {
            self.sync_active_resolving_stack_object_for_prompt(Some(&continuation.checkpoint));
            self.priority_state.pending_continuation = None;
            continuation.checkpoint.diag_tag = "continuation_refresh";
            continuation.speculative_progress = match (&next_ctx, &result) {
                (DecisionContext::Boolean(_), Ok(progress)) => Some(progress.clone()),
                _ => None,
            };
            self.pending_live_continuation = Some(continuation);
            self.pending_decision = Some(next_ctx);
            return self.snapshot();
        }

        match result {
            Ok(progress) => self.finish_live_priority_dispatch(
                progress,
                None,
                Some(continuation.checkpoint.clone()),
            ),
            Err(err) => {
                self.restore_replay_checkpoint(&continuation.checkpoint);
                self.priority_state.pending_continuation = None;
                self.pending_live_continuation = Some(continuation);
                self.pending_decision = pending_ctx;
                Err(runtime_execution_error(&format!(
                    "live continuation refresh failed: {err}"
                )))
            }
        }
    }

    fn capture_replay_checkpoint_tagged(&self, tag: &'static str) -> ReplayCheckpoint {
        ReplayCheckpoint {
            game: Box::new(self.game.clone()),
            trigger_queue: self.trigger_queue.clone(),
            priority_state: self.priority_state.clone(),
            game_over: self.game_over.clone(),
            id_counters: snapshot_id_counters(),
            public_hand_disclosures: self.public_hand_disclosure_identities(),
            payment_disclosure_generation: self.payment_disclosure_generation,
            irreversible_mana_lock_generation: self.irreversible_mana_lock_generation,
            diag_tag: tag,
        }
    }

    pub(super) fn capture_replay_checkpoint(&self) -> ReplayCheckpoint {
        self.capture_replay_checkpoint_tagged("untagged")
    }

    // Restore the complete session transaction while carrying only the
    // actual suspended decision's controller view from the executed game.
    fn restore_execution_replay_checkpoint(&mut self, checkpoint: &ReplayCheckpoint, pending: bool) {
        let suspended = self.game.clone();
        self.restore_replay_checkpoint(checkpoint);
        let restored = std::mem::replace(&mut self.game, suspended);
        self.game.restore_execution_checkpoint(restored, pending);
    }

    fn restore_replay_checkpoint(&mut self, checkpoint: &ReplayCheckpoint) {
        // Priority replay also restores ordinary checkpoints before each prompt.
        // Keep the last presentation result and recompute its non-mana gates.

        self.priority_affordability_seed_key = None;
        self.priority_affordability_completed_key = None;
        restore_id_counters(checkpoint.id_counters);
        self.game = (*checkpoint.game).clone();
        self.trigger_queue = checkpoint.trigger_queue.clone();
        self.priority_state = checkpoint.priority_state.clone();
        self.game_over = checkpoint.game_over.clone();
        self.last_crypto_requirements.clear();
        self.pending_decision_game = None;
        self.pending_crypto_audit_before = None;
    }

    pub(super) fn clear_active_resolving_stack_object(&mut self) {
        self.active_resolving_stack_object = None;
    }

    fn sync_active_resolving_stack_object(&mut self, checkpoint: Option<&ReplayCheckpoint>) {
        if let Some(checkpoint) = checkpoint {
            self.update_active_resolving_stack_object_from_checkpoint(checkpoint);
        } else {
            self.clear_active_resolving_stack_object();
        }
    }

    fn sync_active_resolving_stack_object_for_prompt(
        &mut self,
        checkpoint: Option<&ReplayCheckpoint>,
    ) {
        if self.priority_action_chain_still_pending() {
            self.clear_active_resolving_stack_object();
        } else {
            self.sync_active_resolving_stack_object(checkpoint);
        }
    }

    fn resolving_stack_object_from_checkpoint(
        &self,
        checkpoint: &ReplayCheckpoint,
    ) -> Option<StackObjectSnapshot> {
        let entry = checkpoint.game.stack.last()?;
        let decision_game = self.pending_decision_game.as_deref().unwrap_or(&self.game);
        if checkpoint.game.stack.len() != decision_game.stack.len() + 1 {
            return None;
        }
        if decision_game.stack
            .iter()
            // By stack identity: another ability of the same source may
            // still be on the stack.
            .any(|current| {
                current.is_ability == entry.is_ability && current.target_id() == entry.target_id()
            })
        {
            return None;
        }
        Some(build_stack_object_snapshot(
            &self.game,
            self.perspective,
            self.active_viewed_cards.as_ref(),
            entry,
        ))
    }

    fn update_active_resolving_stack_object_from_checkpoint(
        &mut self,
        checkpoint: &ReplayCheckpoint,
    ) {
        self.active_resolving_stack_object =
            self.resolving_stack_object_from_checkpoint(checkpoint);
    }

    pub(super) fn execute_with_replay(
        &mut self,
        checkpoint: &ReplayCheckpoint,
        root: &ReplayRoot,
        nested_answers: &[ReplayDecisionAnswer],
    ) -> Result<ReplayOutcome, JsValue> {
        let total_started_at = PerfTimer::start();
        let mut perf = ReplayExecutionPerfMetrics {
            root_kind: replay_root_kind(root).to_string(),
            ..ReplayExecutionPerfMetrics::default()
        };
        self.last_replay_execution_perf = None;

        let restore_started_at = PerfTimer::start();
        let carry_viewed_cards = self.active_viewed_cards.clone();
        let carry_audit_viewed_cards = self.active_audit_viewed_cards.clone();
        let pending_crypto_audit_before = self.pending_crypto_audit_before.take();
        self.restore_replay_checkpoint(checkpoint);
        self.pending_crypto_audit_before = pending_crypto_audit_before;
        perf.restore_checkpoint_ms = restore_started_at.elapsed_ms();
        self.active_viewed_cards = None;
        self.pending_decision_game = None;
        self.active_audit_viewed_cards.clear();
        self.clear_active_resolving_stack_object();

        let mut replay_dm = WasmReplayDecisionMaker::new(nested_answers);

        let root_execution_started_at = PerfTimer::start();
        let result = match root {
            ReplayRoot::PrivateHandSpecialAction(reservation) => {
                let result=self.execute_private_cost_replay(reservation,&mut replay_dm);
                if result.is_err(){replay_dm.pending_context=None;replay_dm.pending_game=None;replay_dm.viewed_cards=None;replay_dm.audit_viewed_cards.clear();}
                result
            },
            ReplayRoot::Response(response) => apply_priority_response_with_dm(
                &mut self.game,
                &mut self.trigger_queue,
                &mut self.priority_state,
                response,
                &mut replay_dm,
            )
            .map_err(|e| format!("{e}")),
            ReplayRoot::Advance => {
                // Resume only until the next externally visible priority/decision boundary.
                // Using run_priority_loop_with here would auto-pass any fresh pass-only
                // windows after a nested answer (for example, after trigger ordering),
                // which skips the per-trigger priority opportunities players must get.
                advance_priority_with_dm(&mut self.game, &mut self.trigger_queue, &mut replay_dm)
                    .map_err(|e| format!("{e}"))
            }
            ReplayRoot::ForceTurnFaceUp { player, object } => self
                .force_turn_face_up_with_dm(*player, *object, &mut replay_dm)
                .map(|()| GameProgress::Continue)
                .map_err(|error| format!("forced face-up failed: {error:?}")),
            ReplayRoot::AddCardToZone {
                player,
                card_name,
                zone,
                skip_triggers,
            } => {
                self.ensure_card_definitions_loaded([card_name.as_str()]);
                match self.load_compilable_card_definition(card_name) {
                    Ok(definition) => self
                        .add_card_to_zone_with_dm(
                            *player,
                            &definition,
                            *zone,
                            *skip_triggers,
                            &mut replay_dm,
                        )
                        .map(|_| GameProgress::Continue),
                    Err(err) => Err(err
                        .as_string()
                        .unwrap_or_else(|| "failed to load card for replay".to_string())),
                }
            }
        };
        perf.root_execution_ms = root_execution_started_at.elapsed_ms();
        perf.priority_action = last_priority_action_perf();
        perf.priority_advance = last_priority_advance_perf();

        let finish_started_at = PerfTimer::start();
        self.prompt_follows_action = replay_dm.prompt_follows_action;
        let (pending_context, viewed_cards, audit_viewed_cards, pending_game) = replay_dm.finish();
        // Untrusted isolated payment staging is never an audit world. Once
        // the retained root has its authenticated source face, native commit
        // has validated the complete occurrence/cost before any body prompt;
        // its ordinary exact pending world must render new body candidates.
        let untrusted_private_stage=matches!(root,ReplayRoot::PrivateHandSpecialAction(reservation)
            if !checkpoint.game.is_publicly_revealed_hidden_card(reservation.source()));
        self.pending_decision_game = if untrusted_private_stage { None } else { pending_game };
        perf.decision_maker_finish_ms = finish_started_at.elapsed_ms();
        self.active_viewed_cards =
            merge_carried_active_viewed_cards(carry_viewed_cards, viewed_cards);
        self.active_audit_viewed_cards = if audit_viewed_cards.is_empty() {
            carry_audit_viewed_cards
        } else {
            audit_viewed_cards
        };

        if let Some(next_ctx) = pending_context {
            self.sync_active_resolving_stack_object_for_prompt(Some(checkpoint));
            let outcome = ReplayOutcome::NeedsDecision(next_ctx);
            perf.outcome_kind = replay_outcome_kind(&outcome).to_string();
            perf.total_ms = total_started_at.elapsed_ms();
            self.last_replay_execution_perf = Some(perf);
            return Ok(outcome);
        }

        match result {
            Ok(progress) => {
                if matches!(progress, GameProgress::NeedsDecisionCtx(_)) {
                    self.sync_active_resolving_stack_object_for_prompt(Some(checkpoint));
                } else {
                    self.clear_active_resolving_stack_object();
                }
                let outcome = ReplayOutcome::Complete(progress);
                perf.outcome_kind = replay_outcome_kind(&outcome).to_string();
                if let ReplayOutcome::Complete(progress) = &outcome {
                    perf.progress_kind = Some(game_progress_kind(progress).to_string());
                }
                perf.total_ms = total_started_at.elapsed_ms();
                self.last_replay_execution_perf = Some(perf);
                Ok(outcome)
            }
            Err(e) => {
                self.active_viewed_cards = None;
                self.pending_decision_game = None;
                self.active_audit_viewed_cards.clear();
                self.clear_active_resolving_stack_object();
                self.restore_replay_checkpoint(checkpoint);
                perf.outcome_kind = "error".to_string();
                perf.total_ms = total_started_at.elapsed_ms();
                self.last_replay_execution_perf = Some(perf);
                Err(runtime_execution_error(&format!("dispatch failed: {e}")))
            }
        }
    }

    fn command_to_replay_answer(
        &mut self,
        ctx: &DecisionContext,
        command: UiCommand,
    ) -> Result<ReplayDecisionAnswer, JsValue> {
        match (ctx, command) {
            (DecisionContext::ManaPayment(_), UiCommand::ManaPayment { response }) => {
                Ok(ReplayDecisionAnswer::ManaPayment(response.into_runtime()?))
            }
            (DecisionContext::Boolean(boolean), UiCommand::SelectOptions { option_indices }) => {
                let legal = if boolean.can_accept {
                    &[0usize, 1usize][..]
                } else {
                    &[0usize][..]
                };
                validate_option_selection(1, Some(1), &option_indices, legal)?;
                let choice = option_indices
                    .first()
                    .copied()
                    .ok_or_else(|| runtime_execution_error("boolean choice requires one option"))?;
                Ok(ReplayDecisionAnswer::Boolean(choice == 1))
            }
            (DecisionContext::Number(number), UiCommand::NumberChoice { value }) => {
                if value < number.min || value > number.max {
                    return Err(runtime_execution_error(&format!(
                        "number out of range: expected {}..={}, got {}",
                        number.min, number.max, value
                    )));
                }
                Ok(ReplayDecisionAnswer::Number(value))
            }
            (DecisionContext::TextInput(text), UiCommand::TextChoice { value }) => {
                let value = value.trim();
                if value.is_empty() {
                    return Err(runtime_execution_error("text choice cannot be empty"));
                }
                if text.require_known_value && !self.valid_name_for_choice(text, value) {
                    return Err(runtime_execution_error(&format!("invalid card name for this choice: {value}")));
                }
                Ok(ReplayDecisionAnswer::Text(value.to_string()))
            }
            (
                DecisionContext::SelectOptions(options),
                UiCommand::SelectOptions { option_indices },
            ) => {
                validate_replay_option_selection(options, &option_indices)
                    .map_err(|err| runtime_execution_error(&err))?;
                Ok(ReplayDecisionAnswer::Options(option_indices))
            }
            (
                DecisionContext::Priority(priority),
                UiCommand::PriorityAction {
                    action_index,
                    action_ref,
                },
            ) => {
                let action = resolve_priority_action(&self.game, priority, action_index, action_ref.as_ref())
                    .map_err(|error| runtime_execution_error(&format!("priority action analysis failed: {error}")))?
                    .ok_or_else(|| {
                    if let Some(action_ref) = action_ref.as_ref() {
                        runtime_execution_error(&format!("invalid priority action ref: {action_ref:?}"))
                    } else if let Some(action_index) = action_index {
                        runtime_execution_error(&format!("invalid priority action index: {action_index}"))
                    } else {
                        runtime_execution_error("missing priority action selector")
                    }
                })?;
                Ok(ReplayDecisionAnswer::Priority(action))
            }
            (
                DecisionContext::SelectObjects(objects),
                UiCommand::SelectObjects {
                    object_ids,
                    object_stable_ids,
                    object_hidden_refs,
                },
            ) => {
                let object_ids = normalize_select_object_choice_ids(
                    &self.game,
                    objects,
                    &object_ids,
                    &object_stable_ids,
                    &object_hidden_refs,
                )?;
                let legal_ids: Vec<u64> = objects
                    .candidates
                    .iter()
                    .filter(|obj| obj.legal)
                    .map(|obj| obj.id.0)
                    .collect();
                validate_object_selection(
                    objects.min,
                    objects.max,
                    objects.allow_partial_completion,
                    &object_ids,
                    &legal_ids,
                )?;
                Ok(ReplayDecisionAnswer::Objects(
                    object_ids
                        .into_iter()
                        .map(ObjectId::from_raw)
                        .collect::<Vec<_>>(),
                ))
            }
            (DecisionContext::Order(order), UiCommand::SelectOptions { option_indices }) => {
                let legal: Vec<usize> = (0..order.items.len()).collect();
                validate_option_selection(
                    order.items.len(),
                    Some(order.items.len()),
                    &option_indices,
                    &legal,
                )?;
                if unique_indices(&option_indices).len() != order.items.len() {
                    return Err(runtime_execution_error(
                        "ordering requires each option index exactly once",
                    ));
                }
                Ok(ReplayDecisionAnswer::Order(
                    option_indices
                        .into_iter()
                        .filter_map(|index| order.items.get(index).map(|(id, _)| *id))
                        .collect(),
                ))
            }
            (
                DecisionContext::Distribute(distribute),
                UiCommand::SelectOptions { option_indices },
            ) => {
                let legal: Vec<usize> = (0..distribute.targets.len()).collect();
                validate_option_selection(
                    0,
                    Some(distribute.total as usize),
                    &option_indices,
                    &legal,
                )?;

                if distribute.targets.is_empty() || distribute.total == 0 {
                    return Ok(ReplayDecisionAnswer::Distribute(Vec::new()));
                }

                let mut counts: HashMap<usize, u32> = HashMap::new();
                for index in option_indices {
                    *counts.entry(index).or_insert(0) += 1;
                }

                let total_assigned: u32 = counts.values().sum();
                if total_assigned != distribute.total {
                    return Err(runtime_execution_error(&format!(
                        "distribution must assign exactly {} total (got {})",
                        distribute.total, total_assigned
                    )));
                }

                if distribute.min_per_target > 0
                    && counts
                        .values()
                        .any(|amount| *amount > 0 && *amount < distribute.min_per_target)
                {
                    return Err(runtime_execution_error(&format!(
                        "each selected target must receive at least {}",
                        distribute.min_per_target
                    )));
                }

                let mut allocations: Vec<(Target, u32)> = Vec::new();
                for index in 0..distribute.targets.len() {
                    let Some(amount) = counts.get(&index).copied() else {
                        continue;
                    };
                    if amount == 0 {
                        continue;
                    }
                    allocations.push((distribute.targets[index].target, amount));
                }
                Ok(ReplayDecisionAnswer::Distribute(allocations))
            }
            (DecisionContext::Colors(colors), UiCommand::SelectOptions { option_indices }) => {
                if colors.count == 0 {
                    validate_option_selection(0, Some(0), &option_indices, &[])?;
                    return Ok(ReplayDecisionAnswer::Colors(Vec::new()));
                }

                let choices = colors_for_context(colors);
                if choices.is_empty() {
                    return Err(runtime_execution_error("no legal colors in colors decision"));
                }
                let legal: Vec<usize> = (0..choices.len()).collect();
                let max = if colors.same_color {
                    1
                } else {
                    colors.count as usize
                };
                validate_option_selection(1, Some(max), &option_indices, &legal)?;

                if colors.same_color {
                    let choice = option_indices.first().copied().ok_or_else(|| {
                        runtime_execution_error("color choice requires selecting one option")
                    })?;
                    let color = choices.get(choice).copied().ok_or_else(|| {
                        runtime_execution_error("selected color option is out of range")
                    })?;
                    return Ok(ReplayDecisionAnswer::Colors(vec![
                        color;
                        colors.count as usize
                    ]));
                }

                let mut selected: Vec<ironsmith::color::Color> = option_indices
                    .iter()
                    .copied()
                    .filter_map(|index| choices.get(index).copied())
                    .collect();
                if selected.is_empty() {
                    return Err(runtime_execution_error("choose at least one color"));
                }
                let desired = colors.count as usize;
                if selected.len() > desired {
                    selected.truncate(desired);
                }
                if selected.len() < desired {
                    let pad = selected[0];
                    selected.resize(desired, pad);
                }
                Ok(ReplayDecisionAnswer::Colors(selected))
            }
            (DecisionContext::Counters(counters), UiCommand::SelectCounters { allocations }) => {
                validate_counter_allocations(counters, &allocations)
                    .map(ReplayDecisionAnswer::Counters)
                    .map_err(|error| runtime_execution_error(&error))
            }
            (DecisionContext::Counters(counters), UiCommand::SelectOptions { option_indices }) => {
                let mut allocations: Vec<CounterAllocation> = Vec::new();
                let mut positions: HashMap<usize, usize> = HashMap::new();
                for index in option_indices {
                    if let Some(position) = positions.get(&index).copied() {
                        allocations[position].count = allocations[position].count.checked_add(1)
                            .ok_or_else(|| runtime_execution_error("counter allocation exceeds per-kind range"))?;
                    } else {
                        positions.insert(index, allocations.len());
                        allocations.push(CounterAllocation { index, count: 1 });
                    }
                }
                validate_counter_allocations(counters, &allocations)
                    .map(ReplayDecisionAnswer::Counters)
                    .map_err(|error| runtime_execution_error(&error))
            }
            (
                DecisionContext::Partition(partition),
                UiCommand::SelectObjects { object_ids, .. },
            ) => {
                let legal_ids: Vec<u64> = partition.cards.iter().map(|(id, _)| id.0).collect();
                validate_object_selection(
                    0,
                    Some(legal_ids.len()),
                    false,
                    &object_ids,
                    &legal_ids,
                )?;
                Ok(ReplayDecisionAnswer::Partition(
                    unique_object_ids(&object_ids)
                        .into_iter()
                        .map(ObjectId::from_raw)
                        .collect(),
                ))
            }
            (
                DecisionContext::Proliferate(proliferate),
                UiCommand::SelectOptions { option_indices },
            ) => {
                let permanent_count = proliferate.eligible_permanents.len();
                let total_options = permanent_count + proliferate.eligible_players.len();
                let legal: Vec<usize> = (0..total_options).collect();
                validate_option_selection(0, Some(total_options), &option_indices, &legal)?;

                let mut response = ironsmith::decisions::specs::ProliferateResponse::default();
                for index in unique_indices(&option_indices) {
                    if index < permanent_count {
                        if let Some((permanent, _)) = proliferate.eligible_permanents.get(index) {
                            response.permanents.push(*permanent);
                        }
                        continue;
                    }
                    let player_index = index - permanent_count;
                    if let Some((player, _)) = proliferate.eligible_players.get(player_index) {
                        response.players.push(*player);
                    }
                }
                Ok(ReplayDecisionAnswer::Proliferate(response))
            }
            (DecisionContext::Targets(targets_ctx), UiCommand::SelectTargets { targets }) => {
                let converted = convert_and_validate_targets(targets_ctx, targets)
                    .map_err(|err| runtime_execution_error(&err))?;
                Ok(ReplayDecisionAnswer::Targets(converted))
            }
            (
                DecisionContext::Attackers(attackers),
                UiCommand::DeclareAttackers { declarations, .. },
            ) => {
                let converted = validate_attacker_declarations(attackers, &declarations)?
                    .into_iter()
                    .map(
                        |declaration| ironsmith::decisions::spec::AttackerDeclaration {
                            creature: declaration.creature,
                            target: declaration.target,
                        },
                    )
                    .collect();
                Ok(ReplayDecisionAnswer::Attackers(converted))
            }
            (DecisionContext::Blockers(blockers), UiCommand::DeclareBlockers { declarations }) => {
                let converted = validate_blocker_declarations(blockers, &declarations)?
                    .into_iter()
                    .map(
                        |declaration| ironsmith::decisions::spec::BlockerDeclaration {
                            blocker: declaration.blocker,
                            blocking: declaration.blocking,
                        },
                    )
                    .collect();
                Ok(ReplayDecisionAnswer::Blockers(converted))
            }
            (DecisionContext::Modes(modes), UiCommand::SelectOptions { option_indices }) => {
                use ironsmith::decisions::DecisionSpec;
                let DecisionContext::SelectOptions(options) =
                    modes.spec.build_context(modes.player, modes.source, &self.game)
                else {
                    unreachable!("mode specifications build option choices");
                };
                validate_replay_option_selection(&options, &option_indices)
                    .map_err(|err| runtime_execution_error(&err))?;
                Ok(ReplayDecisionAnswer::Options(option_indices))
            }
            (
                DecisionContext::HybridChoice(hybrid),
                UiCommand::SelectOptions { option_indices },
            ) => {
                let legal: Vec<usize> = hybrid.options.iter().map(|opt| opt.index).collect();
                validate_option_selection(1, Some(1), &option_indices, &legal)?;
                Ok(ReplayDecisionAnswer::Options(option_indices))
            }
            (ctx, _) => Err(runtime_execution_error(&format!(
                "command type does not match pending replay decision: {}",
                decision_context_kind(ctx)
            ))),
        }
    }

    pub(super) fn command_to_response(
        &self,
        ctx: &DecisionContext,
        command: UiCommand,
    ) -> Result<PriorityResponse, JsValue> {
        let command_kind = crate::ui_command_kind(&command);
        match (ctx, command) {
            (DecisionContext::ManaPayment(_), UiCommand::ManaPayment { response }) => {
                Ok(PriorityResponse::ManaPaymentPlan(response.into_runtime()?))
            }
            (
                DecisionContext::Priority(priority),
                UiCommand::PriorityAction {
                    action_index,
                    action_ref,
                },
            ) => {
                let action = resolve_priority_action(&self.game, priority, action_index, action_ref.as_ref())
                    .map_err(|error| JsValue::from_str(&format!("priority action analysis failed: {error}")))?
                    .ok_or_else(|| {
                    if let Some(action_ref) = action_ref.as_ref() {
                        JsValue::from_str(&format!("invalid priority action ref: {action_ref:?}"))
                    } else if let Some(action_index) = action_index {
                        JsValue::from_str(&format!("invalid priority action index: {action_index}"))
                    } else {
                        JsValue::from_str("missing priority action selector")
                    }
                })?;
                Ok(PriorityResponse::PriorityAction(action))
            }
            (DecisionContext::Number(number), UiCommand::NumberChoice { value }) => {
                if value < number.min || value > number.max {
                    return Err(JsValue::from_str(&format!(
                        "number out of range: expected {}..={}, got {}",
                        number.min, number.max, value
                    )));
                }
                if number.is_x_value {
                    Ok(PriorityResponse::XValue(value))
                } else {
                    Ok(PriorityResponse::NumberChoice(value))
                }
            }
            (DecisionContext::TextInput(_), UiCommand::TextChoice { .. }) => {
                Err(JsValue::from_str(
                    "text input decisions should be replayed through their originating effect",
                ))
            }
            (
                DecisionContext::SelectOptions(options),
                UiCommand::SelectOptions { option_indices },
            ) => {
                let legal_indices: Vec<usize> = options
                    .options
                    .iter()
                    .filter(|o| o.legal)
                    .map(|o| o.index)
                    .collect();
                validate_option_selection(
                    options.min,
                    Some(options.max),
                    &option_indices,
                    &legal_indices,
                )?;
                self.map_select_options_response(options, option_indices)
            }
            (DecisionContext::Modes(modes), UiCommand::SelectOptions { option_indices }) => {
                let legal: Vec<usize> = modes
                    .spec
                    .modes
                    .iter()
                    .filter(|mode| mode.legal)
                    .map(|mode| mode.index)
                    .collect();
                validate_option_selection(
                    modes.spec.min_modes,
                    Some(modes.spec.max_modes),
                    &option_indices,
                    &legal,
                )?;
                Ok(PriorityResponse::Modes(option_indices))
            }
            (
                DecisionContext::HybridChoice(hybrid),
                UiCommand::SelectOptions { option_indices },
            ) => {
                let legal: Vec<usize> = hybrid.options.iter().map(|opt| opt.index).collect();
                validate_option_selection(1, Some(1), &option_indices, &legal)?;
                let choice = option_indices.first().copied().ok_or_else(|| {
                    JsValue::from_str("hybrid choice requires selecting one option")
                })?;
                Ok(PriorityResponse::HybridChoice(choice))
            }
            (
                DecisionContext::SelectObjects(objects),
                UiCommand::SelectObjects {
                    object_ids,
                    object_stable_ids,
                    object_hidden_refs,
                },
            ) => {
                let object_ids = normalize_select_object_choice_ids(
                    &self.game,
                    objects,
                    &object_ids,
                    &object_stable_ids,
                    &object_hidden_refs,
                )?;
                let legal_ids: Vec<u64> = objects
                    .candidates
                    .iter()
                    .filter(|obj| obj.legal)
                    .map(|obj| obj.id.0)
                    .collect();
                validate_object_selection(
                    objects.min,
                    objects.max,
                    objects.allow_partial_completion,
                    &object_ids,
                    &legal_ids,
                )?;

                let chosen = object_ids.first().copied().ok_or_else(|| {
                    JsValue::from_str("select_objects requires one chosen object")
                })?;
                if let Some(pending) = self.priority_state.pending_activation.as_ref() {
                    match pending.stage {
                        ActivationStage::ChoosingSacrifice => Ok(
                            PriorityResponse::SacrificeTarget(ObjectId::from_raw(chosen)),
                        ),
                        ActivationStage::ChoosingCardCost | ActivationStage::ChoosingCostReferences => {
                            Ok(PriorityResponse::CardCostChoice(ObjectId::from_raw(chosen)))
                        }
                        _ => Err(JsValue::from_str(
                            "SelectObjects received while activation is not in an object-cost stage",
                        )),
                    }
                } else if self
                    .priority_state
                    .pending_cast
                    .as_ref()
                    .is_some_and(|pending| {
                        matches!(
                            pending.stage,
                            CastStage::ChoosingSacrifice | CastStage::ChoosingCardCost
                        )
                    })
                {
                    Ok(PriorityResponse::CardCostChoice(ObjectId::from_raw(chosen)))
                } else {
                    let cast_stage = self
                        .priority_state
                        .pending_cast
                        .as_ref()
                        .map(|p| p.stage.to_string());
                    let act_stage = self
                        .priority_state
                        .pending_activation
                        .as_ref()
                        .map(|p| p.stage.to_string());
                    Err(JsValue::from_str(&format!(
                        "unsupported SelectObjects context in priority flow \
                         (pending_cast={}, pending_activation={})",
                        cast_stage.as_deref().unwrap_or("none"),
                        act_stage.as_deref().unwrap_or("none"),
                    )))
                }
            }
            (DecisionContext::Targets(targets_ctx), UiCommand::SelectTargets { targets }) => {
                let converted = convert_and_validate_targets(targets_ctx, targets)
                    .map_err(|err| JsValue::from_str(&err))?;
                Ok(PriorityResponse::Targets(converted))
            }
            (
                DecisionContext::Attackers(attackers),
                UiCommand::DeclareAttackers { declarations, .. },
            ) => {
                let converted = validate_attacker_declarations(attackers, &declarations)?;
                Ok(PriorityResponse::Attackers(converted))
            }
            (DecisionContext::Blockers(blockers), UiCommand::DeclareBlockers { declarations }) => {
                let converted = validate_blocker_declarations(blockers, &declarations)?;
                Ok(PriorityResponse::Blockers {
                    defending_player: blockers.player,
                    declarations: converted,
                })
            }
            (DecisionContext::Modes(_), UiCommand::NumberChoice { .. })
            | (DecisionContext::Modes(_), UiCommand::SelectObjects { .. })
            | (DecisionContext::Modes(_), UiCommand::SelectTargets { .. })
            | (DecisionContext::Modes(_), UiCommand::DeclareAttackers { .. })
            | (DecisionContext::Modes(_), UiCommand::DeclareBlockers { .. })
            | (DecisionContext::HybridChoice(_), UiCommand::PriorityAction { .. })
            | (DecisionContext::HybridChoice(_), UiCommand::NumberChoice { .. })
            | (DecisionContext::HybridChoice(_), UiCommand::SelectObjects { .. })
            | (DecisionContext::HybridChoice(_), UiCommand::SelectTargets { .. })
            | (DecisionContext::HybridChoice(_), UiCommand::DeclareAttackers { .. })
            | (DecisionContext::HybridChoice(_), UiCommand::DeclareBlockers { .. })
            | (DecisionContext::SelectOptions(_), UiCommand::PriorityAction { .. })
            | (DecisionContext::SelectOptions(_), UiCommand::NumberChoice { .. })
            | (DecisionContext::SelectOptions(_), UiCommand::SelectObjects { .. })
            | (DecisionContext::SelectOptions(_), UiCommand::SelectTargets { .. })
            | (DecisionContext::SelectOptions(_), UiCommand::DeclareAttackers { .. })
            | (DecisionContext::SelectOptions(_), UiCommand::DeclareBlockers { .. })
            | (DecisionContext::SelectObjects(_), UiCommand::PriorityAction { .. })
            | (DecisionContext::SelectObjects(_), UiCommand::NumberChoice { .. })
            | (DecisionContext::SelectObjects(_), UiCommand::SelectOptions { .. })
            | (DecisionContext::SelectObjects(_), UiCommand::SelectTargets { .. })
            | (DecisionContext::SelectObjects(_), UiCommand::DeclareAttackers { .. })
            | (DecisionContext::SelectObjects(_), UiCommand::DeclareBlockers { .. })
            | (DecisionContext::Targets(_), UiCommand::PriorityAction { .. })
            | (DecisionContext::Targets(_), UiCommand::NumberChoice { .. })
            | (DecisionContext::Targets(_), UiCommand::SelectObjects { .. })
            | (DecisionContext::Targets(_), UiCommand::SelectOptions { .. })
            | (DecisionContext::Targets(_), UiCommand::DeclareAttackers { .. })
            | (DecisionContext::Targets(_), UiCommand::DeclareBlockers { .. })
            | (DecisionContext::Number(_), UiCommand::PriorityAction { .. })
            | (DecisionContext::Number(_), UiCommand::SelectOptions { .. })
            | (DecisionContext::Number(_), UiCommand::SelectObjects { .. })
            | (DecisionContext::Number(_), UiCommand::SelectTargets { .. })
            | (DecisionContext::Number(_), UiCommand::DeclareAttackers { .. })
            | (DecisionContext::Number(_), UiCommand::DeclareBlockers { .. })
            | (DecisionContext::Priority(_), UiCommand::NumberChoice { .. })
            | (DecisionContext::Priority(_), UiCommand::SelectOptions { .. })
            | (DecisionContext::Priority(_), UiCommand::SelectObjects { .. })
            | (DecisionContext::Priority(_), UiCommand::SelectTargets { .. })
            | (DecisionContext::Priority(_), UiCommand::DeclareAttackers { .. })
            | (DecisionContext::Priority(_), UiCommand::DeclareBlockers { .. })
            | (DecisionContext::Attackers(_), UiCommand::PriorityAction { .. })
            | (DecisionContext::Attackers(_), UiCommand::NumberChoice { .. })
            | (DecisionContext::Attackers(_), UiCommand::SelectOptions { .. })
            | (DecisionContext::Attackers(_), UiCommand::SelectObjects { .. })
            | (DecisionContext::Attackers(_), UiCommand::SelectTargets { .. })
            | (DecisionContext::Attackers(_), UiCommand::DeclareBlockers { .. })
            | (DecisionContext::Blockers(_), UiCommand::PriorityAction { .. })
            | (DecisionContext::Blockers(_), UiCommand::NumberChoice { .. })
            | (DecisionContext::Blockers(_), UiCommand::SelectOptions { .. })
            | (DecisionContext::Blockers(_), UiCommand::SelectObjects { .. })
            | (DecisionContext::Blockers(_), UiCommand::SelectTargets { .. })
            | (DecisionContext::Blockers(_), UiCommand::DeclareAttackers { .. }) => {
                Err(JsValue::from_str(&format!(
                    "command type does not match pending decision (decision={}, command={}, \
                     pending_cast={}, pending_activation={})",
                    decision_context_kind(ctx),
                    command_kind,
                    self.priority_state
                        .pending_cast
                        .as_ref()
                        .map(|pending| pending.stage.to_string())
                        .unwrap_or_else(|| "none".to_string()),
                    self.priority_state
                        .pending_activation
                        .as_ref()
                        .map(|pending| pending.stage.to_string())
                        .unwrap_or_else(|| "none".to_string()),
                )))
            }
            (_, _) => Err(JsValue::from_str(&format!(
                "pending decision type is not yet supported in WASM dispatch: {}",
                decision_context_kind(ctx)
            ))),
        }
    }

    fn map_select_options_response(
        &self,
        options: &ironsmith::decisions::context::SelectOptionsContext,
        option_indices: Vec<usize>,
    ) -> Result<PriorityResponse, JsValue> {
        if self.game.effect_store.pending_replacement_choice.is_some() {
            let choice = option_indices.first().copied().ok_or_else(|| {
                JsValue::from_str("replacement effect choice requires one selected option")
            })?;
            return Ok(PriorityResponse::ReplacementChoice(choice));
        }
        if options.exile_face_down_choice {
            if !self.priority_state.pending_exile_face_down.as_ref().is_some_and(|pending|
                options.source == Some(pending.card_id) && options.player == pending.player) {
                return Err(payment_disclosure_error("face-down exile option has no matching native owner"));
            }
            let choice = option_indices.first().copied().ok_or_else(|| payment_disclosure_error("face-down declaration requires one option"))?;
            return Ok(PriorityResponse::ExileFaceDownChoice(choice));
        }
        if options.exile_play_choice {
            if !self.priority_state.pending_exile_play.as_ref().is_some_and(|pending|
                options.source == Some(pending.card_id) && options.player == pending.player) {
                return Err(payment_disclosure_error("opened exile option has no matching native owner"));
            }
            let choice = option_indices.first().copied().ok_or_else(|| {
                payment_disclosure_error("opened exile play requires one selected option")
            })?;
            return Ok(PriorityResponse::ExilePlayChoice(choice));
        }
        if self.priority_state.pending_cast.as_ref().is_some_and(|pending| {
            pending.stage == CastStage::ChoosingX
                && options.source == Some(pending.spell_id)
                && options.player == pending.caster
        }) {
            let [value] = option_indices.as_slice() else {
                return Err(JsValue::from_str("Choose one value of X"));
            };
            return Ok(PriorityResponse::XValue(u32::try_from(*value)
                .map_err(|_| JsValue::from_str("X is out of range"))?));
        }
        if self.priority_state.pending_method_selection.is_some() {
            let choice = option_indices.first().copied().ok_or_else(|| {
                JsValue::from_str("casting method choice requires one selected option")
            })?;
            return Ok(PriorityResponse::CastingMethodChoice(choice));
        }
        if self
            .priority_state
            .pending_cast
            .as_ref()
            .is_some_and(|pending| matches!(pending.stage, CastStage::ChoosingOptionalCosts))
        {
            let mut counts: HashMap<usize, u32> = HashMap::new();
            let mut order: Vec<usize> = Vec::new();
            for index in option_indices {
                if !counts.contains_key(&index) {
                    order.push(index);
                }
                *counts.entry(index).or_insert(0) += 1;
            }
            let choices: Vec<(usize, u32)> = order
                .into_iter()
                .filter_map(|index| counts.get(&index).copied().map(|count| (index, count)))
                .collect();
            return Ok(PriorityResponse::OptionalCosts(choices));
        }
        if self
            .priority_state
            .pending_cast
            .as_ref()
            .is_some_and(|pending| {
                matches!(
                    pending.stage,
                    CastStage::ChoosingAssistPlayer | CastStage::ChoosingAssistContribution
                )
            })
        {
            let choice = option_indices
                .first()
                .copied()
                .ok_or_else(|| JsValue::from_str("Assist choice requires one option"))?;
            return Ok(PriorityResponse::AssistChoice(choice));
        }
        if self
            .priority_state
            .pending_activation
            .as_ref()
            .is_some_and(|pending| {
                matches!(
                    pending.stage,
                    ActivationStage::ChoosingAlternativeCost | ActivationStage::ChoosingNextCost
                )
            })
            || self
                .priority_state
                .pending_cast
                .as_ref()
                .is_some_and(|pending| matches!(pending.stage, CastStage::ChoosingNextCost))
        {
            let choice = option_indices
                .first()
                .copied()
                .ok_or_else(|| JsValue::from_str("next-cost choice requires one option"))?;
            return Ok(PriorityResponse::NextCostChoice(choice));
        }
        let cast_stage = self
            .priority_state
            .pending_cast
            .as_ref()
            .map(|p| p.stage.to_string());
        let act_stage = self
            .priority_state
            .pending_activation
            .as_ref()
            .map(|p| p.stage.to_string());
        Err(JsValue::from_str(&format!(
            "unsupported SelectOptions context in priority flow \
             (pending_cast={}, pending_activation={}, \
             pending_mana_ability={}, pending_method={}, replacement={})",
            cast_stage.as_deref().unwrap_or("none"),
            act_stage.as_deref().unwrap_or("none"),
            self.priority_state.pending_mana_ability.is_some(),
            self.priority_state.pending_method_selection.is_some(),
            self.game.effect_store.pending_replacement_choice.is_some(),
        )))
    }
}

#[cfg(test)]
mod live_action_rollback_tests {
    use super::*;
    use ironsmith::alternative_cast::CastingMethod;
    use ironsmith::cost::OptionalCostsPaid;
    use ironsmith::decision::{LegalAction, compute_legal_actions};
    use ironsmith::decisions::context::SelectableOption;
    use ironsmith::decisions::context::{DecisionContext, PriorityContext};
    use ironsmith::events::cause::EventCause;
    use ironsmith::game_loop::{CastStage, PendingCast};
    use ironsmith::game_state::{Phase, Step};
    use ironsmith::ids::{CardId, ObjectId, PlayerId};
    use ironsmith::mana::{ManaCost, ManaSymbol};
    use ironsmith::provenance::ProvNodeId;
    use ironsmith::types::CardType;
    use ironsmith::zone::Zone;
    use ironsmith_registry_test::cards::builders::CardDefinitionBuilder;

    fn dispatch_priority_action_matching<F>(wasm: &mut WasmGame, mut predicate: F)
    where
        F: FnMut(&LegalAction) -> bool,
    {
        let pending_ctx = wasm
            .pending_decision
            .take()
            .expect("expected pending priority decision");
        let DecisionContext::Priority(priority) = &pending_ctx else {
            panic!("expected priority decision, got {pending_ctx:?}");
        };
        let index = priority
            .actions
            .iter()
            .position(&mut predicate)
            .unwrap_or_else(|| {
                panic!(
                    "expected matching priority action in {:?}",
                    priority.actions
                )
            });
        wasm.dispatch_live_priority_response(
            pending_ctx,
            UiCommand::PriorityAction {
                action_index: Some(index),
                action_ref: None,
            },
        )
        .expect("priority action should dispatch");
        confirm_pending_mana_payment(wasm);
    }

    fn confirm_pending_mana_payment(wasm: &mut WasmGame) {
        let Some(DecisionContext::ManaPayment(payment)) = wasm.pending_decision.as_ref() else {
            return;
        };
        let plan_id = payment.plan.id.to_string();
        let request_hash = payment.plan.request_hash.to_string();
        let pending_ctx = wasm
            .pending_decision
            .take()
            .expect("expected authoritative mana-payment decision");
        let command = UiCommand::ManaPayment {
            response: ManaPaymentCommand::Confirm {
                plan_id,
                request_hash,
            },
        };
        if wasm.pending_live_continuation.is_some() {
            wasm.dispatch_live_priority_continuation(pending_ctx, command)
                .expect("authoritative mana-payment plan should confirm");
        } else {
            wasm.dispatch_live_priority_response(pending_ctx, command)
                .expect("authoritative mana-payment plan should confirm");
        }
    }

    #[test]
    fn sacrifice_trigger_target_prompt_resumes_cost_instead_of_targeting_activation() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let (mut wasm, _) = manual_payment_fixture();
        let compile = |name, text| {
            ironsmith_registry_test::compile_to_runtime_definition(name, text, false).unwrap()
        };
        let oven = wasm.game.create_object_from_definition(
            &compile(
                "Probe Oven",
                "Type: Artifact\n{T}, Sacrifice a creature: Create a Food token.",
            ),
            alice,
            Zone::Battlefield,
        );
        let victim = wasm.game.create_object_from_definition(
            &compile("Probe Victim", "Type: Creature\nPower/Toughness: 1/1"),
            alice,
            Zone::Battlefield,
        );
        let victim_stable = wasm.game.object(victim).unwrap().stable_id;
        let devil = wasm.game.create_object_from_definition(
            &compile("Probe Devil", "Type: Creature\nPower/Toughness: 3/3\nWhenever a player sacrifices a permanent, this creature deals 1 damage to any target."),
            alice, Zone::Battlefield);
        wasm.pending_decision = Some(DecisionContext::Priority(
            PriorityContext::new(
                &wasm.game,
                alice,
                compute_legal_actions(&wasm.game, alice).unwrap(),
            )
            .unwrap(),
        ));
        dispatch_priority_action_matching(&mut wasm, |action| {
            matches!(action,
            LegalAction::ActivateAbility { source, .. } if *source == oven)
        });
        assert!(matches!(
            wasm.pending_decision,
            Some(DecisionContext::SelectObjects(_))
        ));
        dispatch_manual_payment_command(
            &mut wasm,
            UiCommand::SelectObjects {
                object_ids: vec![victim.0],
                object_stable_ids: Vec::new(),
                object_hidden_refs: Vec::new(),
            },
        );
        let Some(DecisionContext::Targets(targets)) = wasm.pending_decision.as_ref() else {
            panic!(
                "expected sacrifice trigger targets, got {:?}",
                wasm.pending_decision
            );
        };
        assert_eq!(targets.source, devil);
        assert!(
            wasm.pending_live_continuation.is_some(),
            "the captured trigger choice belongs to replay of the sacrifice, not Oven's announcement"
        );
        dispatch_manual_payment_command(
            &mut wasm,
            UiCommand::SelectTargets {
                targets: vec![crate::TargetInput::Player { player: bob.0 }],
            },
        );
        let grave_victim = wasm.game.find_object_by_stable_id(victim_stable).unwrap();
        assert_eq!(
            wasm.game.object(grave_victim).unwrap().zone,
            Zone::Graveyard
        );
        assert!(wasm.game.is_tapped(oven));
        for _ in 0..8 {
            if wasm.game.stack_is_empty() {
                break;
            }
            dispatch_pass_priority(&mut wasm);
        }
        assert!(wasm.game.stack_is_empty());
        assert_eq!(wasm.game.player(bob).unwrap().life, 19);
        assert_eq!(
            wasm.game
                .battlefield
                .iter()
                .filter(|id| wasm
                    .game
                    .object(**id)
                    .is_some_and(|object| object.kind == ironsmith::object::ObjectKind::Token
                        && object.subtypes.contains(&ironsmith::Subtype::Food)))
                .count(),
            1
        );
    }

    #[test]
    fn target_announcements_route_directly_only_for_their_pending_source() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        for activated in [false, true] {
            let (mut wasm, unrelated) = manual_payment_fixture();
            let definition = ironsmith_registry_test::compile_to_runtime_definition(
                "Probe Damage",
                if activated {
                    "Type: Artifact\n{0}: This artifact deals 1 damage to any target."
                } else {
                    "Mana Cost: {0}\nType: Instant\nProbe Damage deals 1 damage to any target."
                },
                false,
            )
            .unwrap();
            let source = wasm.game.create_object_from_definition(
                &definition,
                alice,
                if activated {
                    Zone::Battlefield
                } else {
                    Zone::Hand
                },
            );
            wasm.pending_decision = Some(DecisionContext::Priority(
                PriorityContext::new(
                    &wasm.game,
                    alice,
                    compute_legal_actions(&wasm.game, alice).unwrap(),
                )
                .unwrap(),
            ));
            dispatch_priority_action_matching(&mut wasm, |action| match action {
                LegalAction::ActivateAbility { source: id, .. } => activated && *id == source,
                LegalAction::CastSpell { spell_id, .. } => !activated && *spell_id == source,
                _ => false,
            });
            let context = wasm.pending_decision.as_ref().expect("target announcement");
            assert!(matches!(context, DecisionContext::Targets(_)));
            assert!(wasm.decision_uses_live_priority_response(context));
            let mut unrelated_context = context.clone();
            if let DecisionContext::Targets(targets) = &mut unrelated_context {
                targets.source = unrelated;
            }
            assert!(!wasm.decision_uses_live_priority_response(&unrelated_context));
        }
    }

    #[test]
    fn additional_mana_alternative_legality_prices_the_complete_cost() {
        let _guard = crate::test_id_counter_guard();
        for (land_count, discardable, reduced, expected) in [
            (2, false, false, false), (3, false, false, true),
            (1, true, false, true), (1, false, true, true),
        ] {
            let (mut wasm, _) = manual_payment_fixture();
            let alice = PlayerId::from_index(0);
            for _ in 1..land_count {
                wasm.game.create_object_from_definition(
                    &ironsmith_registry_test::cards::definitions::basic_mountain(), alice, Zone::Battlefield);
            }
            let definition = ironsmith_registry_test::compile_to_runtime_definition(
                "Whole additional cost legality probe",
                "Mana Cost: {R}\nType: Sorcery\nAs an additional cost to cast this spell, discard a card or pay {2}.\nYou gain 1 life.", false).unwrap();
            let spell = wasm.game.create_object_from_definition(&definition, alice, Zone::Hand);
            if discardable {
                wasm.game.create_object_from_definition(
                    &CardDefinitionBuilder::new(CardId::new(), "Discardable additional cost card")
                        .card_types(vec![CardType::Sorcery]).build(), alice, Zone::Hand);
            }
            if reduced {
                let reducer = ironsmith_registry_test::compile_to_runtime_definition(
                    "Whole cost reducer", "Type: Artifact\nSorcery spells you cast cost {2} less to cast.", false).unwrap();
                wasm.game.create_object_from_definition(&reducer, alice, Zone::Battlefield);
            }
            let actions = compute_legal_actions(&wasm.game, alice).unwrap();
            let offered = actions.iter().any(|action| matches!(action,
                LegalAction::CastSpell { spell_id, .. } if *spell_id == spell));
            assert_eq!(offered, expected,
                "base R and additional2 must compete for the same {land_count} lands; the spell cannot discard itself");
        }
    }

    #[test]
    fn alternative_additional_mana_cost_commits_spell_without_rolling_back() {
        run_additional_mana_cost_probe(false, true, false);
    }

    #[test]
    fn additional_mana_alternative_is_included_before_cost_reduction() {
        run_additional_mana_cost_probe(true, true, false);
    }

    #[test]
    fn additional_mana_alternative_preserves_discard_branch() {
        run_additional_mana_cost_probe(false, false, false);
    }

    #[test]
    fn additional_mana_alternative_can_cancel_after_announcement() {
        run_additional_mana_cost_probe(false, true, true);
    }

    fn run_additional_mana_cost_probe(reduced: bool, pay_mana: bool, cancel: bool) {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, first_land) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut lands = vec![first_land];
        for _ in 0..if reduced { 0 } else { 2 } {
            lands.push(wasm.game.create_object_from_definition(
                &ironsmith_registry_test::cards::definitions::basic_mountain(), alice, Zone::Battlefield));
        }
        let compile = |name, text| ironsmith_registry_test::compile_to_runtime_definition(name, text, false).unwrap();
        let spell = wasm.game.create_object_from_definition(&compile("Additional mana probe",
            "Mana Cost: {R}\nType: Instant\nAs an additional cost to cast this spell, discard a card or pay {2}.\nThis spell deals 5 damage to target creature."), alice, Zone::Hand);
        let spell_stable = wasm.game.object(spell).unwrap().stable_id;
        let fodder = wasm.game.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Discard option card").card_types(vec![CardType::Sorcery]).build(),
            alice, Zone::Hand);
        let fodder_stable = wasm.game.object(fodder).unwrap().stable_id;
        let victim = wasm.game.create_object_from_definition(
            &compile("Additional cost target", "Type: Creature\nPower/Toughness: 3/3"), bob, Zone::Battlefield);
        let victim_stable = wasm.game.object(victim).unwrap().stable_id;
        if reduced {
            wasm.game.create_object_from_definition(&compile("Additional cost reducer",
                "Type: Artifact\nInstant spells you cast cost {2} less to cast."), alice, Zone::Battlefield);
        }
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(
            &wasm.game, alice, compute_legal_actions(&wasm.game, alice).unwrap(),
        ).unwrap()));
        dispatch_priority_action_matching(&mut wasm, |action| matches!(action,
            LegalAction::CastSpell { spell_id, .. } if *spell_id == spell));
        let Some(DecisionContext::SelectOptions(options)) = wasm.pending_decision.as_ref() else {
            panic!("expected additional cost alternatives, got {:?}", wasm.pending_decision);
        };
        let mana_option = options.options.iter().find(|option| option.description.contains(if pay_mana { "{2}" } else { "discard" }))
            .expect("extra mana alternative must be offered").index;
        dispatch_manual_payment_command(&mut wasm, UiCommand::SelectOptions { option_indices: vec![mana_option] });
        assert!(matches!(wasm.pending_decision, Some(DecisionContext::Targets(_))));
        assert!(lands.iter().all(|id| !wasm.game.is_tapped(*id)), "announcements must not pay costs");
        if cancel {
            wasm.cancel_decision().expect("cancel after announcing additional cost");
            assert!(wasm.game.stack_is_empty());
            assert!(lands.iter().all(|id| !wasm.game.is_tapped(*id)));
            let spell = wasm.game.find_object_by_stable_id(spell_stable).unwrap();
            assert_eq!(wasm.game.object(spell).unwrap().zone, Zone::Hand);
            assert_eq!(wasm.game.object(fodder).unwrap().zone, Zone::Hand);
            assert!(matches!(wasm.pending_decision, Some(DecisionContext::Priority(_))));
            return;
        }
        dispatch_manual_payment_command(&mut wasm, UiCommand::SelectTargets {
            targets: vec![crate::TargetInput::Object { object: victim.0 }],
        });
        assert!(matches!(wasm.pending_decision, Some(DecisionContext::ManaPayment(_))));
        confirm_pending_mana_payment(&mut wasm);
        if !pay_mana {
            for _ in 0..4 {
                match wasm.pending_decision.as_ref() {
                    Some(DecisionContext::SelectOptions(options)) => {
                        let index = options.options.iter().find(|option| option.legal).unwrap().index;
                        dispatch_manual_payment_command(&mut wasm, UiCommand::SelectOptions { option_indices: vec![index] });
                    }
                    Some(DecisionContext::SelectObjects(_)) => dispatch_manual_payment_command(&mut wasm,
                        UiCommand::SelectObjects { object_ids: vec![fodder.0], object_stable_ids: Vec::new(), object_hidden_refs: Vec::new() }),
                    Some(DecisionContext::Priority(_)) => break,
                    other => panic!("unexpected discard-cost decision: {other:?}"),
                }
            }
        }
        assert!(matches!(wasm.pending_decision, Some(DecisionContext::Priority(_))));
        assert_eq!(wasm.game.stack.len(), 1, "confirming the extra cost must commit the spell");
        assert_eq!(lands.iter().filter(|id| wasm.game.is_tapped(**id)).count(), if !pay_mana || reduced { 1 } else { 3 });
        let fodder = wasm.game.find_object_by_stable_id(fodder_stable).unwrap();
        assert_eq!(wasm.game.object(fodder).unwrap().zone, if pay_mana { Zone::Hand } else { Zone::Graveyard });
        for _ in 0..4 {
            if wasm.game.stack_is_empty() { break; }
            dispatch_pass_priority(&mut wasm);
        }
        let victim = wasm.game.find_object_by_stable_id(victim_stable).unwrap();
        assert_eq!(wasm.game.object(victim).unwrap().zone, Zone::Graveyard);
        assert!(wasm.game.stack_is_empty());
    }

    #[test]
    fn paid_mana_effect_option_resumes_its_effect_and_pays_only_once() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, _) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let mut ability = ironsmith::ability::Ability::mana(
            ironsmith::cost::TotalCost::from_costs(vec![
                ironsmith::costs::Cost::mana(ManaCost::new().add_generic(2)),
                ironsmith::costs::Cost::tap(),
            ]), vec![ManaSymbol::Green; 3],
        );
        let ironsmith::ability::AbilityKind::Activated(activated) = &mut ability.kind else { unreachable!() };
        activated.mana_output = None;
        activated.effects = ironsmith::resolution::ResolutionProgram::from_effects(vec![
            ironsmith::effect::Effect::choose_color(ironsmith::target::PlayerFilter::You),
            ironsmith::effect::Effect::add_mana(vec![ManaSymbol::Green; 3]),
        ]);
        let definition = CardDefinitionBuilder::new(CardId::new(), "Paid color-choice mana probe")
            .card_types(vec![CardType::Land]).with_ability(ability).build();
        let source = wasm.game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        wasm.game.player_mut(alice).unwrap().mana_pool.add(ManaSymbol::Colorless, 2);
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(
            &wasm.game, alice, compute_legal_actions(&wasm.game, alice).unwrap(),
        ).unwrap()));
        dispatch_priority_action_matching(&mut wasm, |action| matches!(action,
            LegalAction::ActivateManaAbility { source: candidate, ability_index: 0 } if *candidate == source
        ));
        assert!(matches!(wasm.pending_decision, Some(DecisionContext::SelectOptions(_))));
        assert!(wasm.pending_live_continuation.is_some(),
            "an effect's generic color choice must resume its captured execution");
        dispatch_manual_payment_command(&mut wasm, UiCommand::SelectOptions { option_indices: vec![4] });
        assert!(matches!(wasm.pending_decision, Some(DecisionContext::Priority(_))));
        assert_eq!(wasm.game.chosen_color(source), Some(ironsmith::color::Color::Green));
        let pool = &wasm.game.player(alice).unwrap().mana_pool;
        assert_eq!((pool.colorless, pool.green), (0, 3));
        assert!(wasm.game.is_tapped(source));
        assert!(wasm.game.stack_is_empty());
        assert!(wasm.priority_state.pending_mana_ability.is_none());
    }

    #[test]
    fn completed_tap_only_mana_returns_to_priority_with_undo() {
        let _guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
        let alice = PlayerId::from_index(0);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner = Some(ironsmith::turn_runner::TurnRunner::from_state_for_sync(
            ironsmith::turn_runner::TurnState::FirstMainPriority,
        ));
        wasm.runner_awaiting_priority = true;

        let source_definition = CardDefinitionBuilder::new(CardId::new(), "Fixed Mana Undo Probe")
            .card_types(vec![CardType::Land])
            .parse_text("{T}: Add {G}{U}.")
            .expect("fixed tap-only mana should parse");
        let source = wasm.game.create_object_from_definition(
            &source_definition, alice, Zone::Battlefield,
        );
        let stable_id = wasm.game.object(source).unwrap().stable_id.0.0;
        // A preexisting resource must survive undo; only the activation is reversed.
        wasm.game.player_mut(alice).unwrap().mana_pool.add(ManaSymbol::Red, 1);
        assert!(ironsmith::game_loop::mana_ability_is_undo_safe(&wasm.game, source, 0));
        wasm.priority_epoch_checkpoint = Some(wasm.capture_replay_checkpoint());
        wasm.pending_decision = Some(DecisionContext::Priority(
            PriorityContext::new(
                &wasm.game,
                alice,
                compute_legal_actions(&wasm.game, alice).expect("complete replacement state"),
            ).expect("complete replacement state"),
        ));

        dispatch_priority_action_matching(&mut wasm, |action| matches!(
            action,
            LegalAction::ActivateManaAbility { source: candidate, ability_index: 0 }
                if *candidate == source
        ));
        assert!(matches!(wasm.pending_decision, Some(DecisionContext::Priority(_))));
        assert!(wasm.game.is_tapped(source));
        assert!(wasm.game.stack.is_empty());
        let pool = &wasm.game.player(alice).unwrap().mana_pool;
        assert_eq!((pool.red, pool.green, pool.blue), (1, 1, 1));
        assert!(wasm.is_cancelable(), "completed safe mana must remain undoable at priority");
        assert_eq!(wasm.visible_undo_land_stable_id(true), Some(stable_id));

        wasm.cancel_decision().expect("undo unspent fixed mana");
        assert!(matches!(wasm.pending_decision, Some(DecisionContext::Priority(_))));
        assert!(!wasm.game.is_tapped(source));
        let pool = &wasm.game.player(alice).unwrap().mana_pool;
        assert_eq!((pool.red, pool.green, pool.blue), (1, 0, 0));
        assert!(wasm.game.stack.is_empty());
        assert!(!wasm.is_cancelable(), "undo should not manufacture another undoable action");
    }

    include!("departure_tests.rs");

    fn manual_payment_fixture() -> (WasmGame, ObjectId) {
        let alice = PlayerId::from_index(0);
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.turn_number = 1;
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner = Some(ironsmith::turn_runner::TurnRunner::from_state_for_sync(
            ironsmith::turn_runner::TurnState::FirstMainPriority,
        ));
        wasm.runner_awaiting_priority = true;
        wasm.priority_state.seed_priority_tracker_for_test(0, 2);
        let mountain = wasm.game.create_object_from_definition(
            &ironsmith_registry_test::cards::definitions::basic_mountain(),
            alice,
            Zone::Battlefield,
        );
        (wasm, mountain)
    }

    fn begin_manual_payment_spell(wasm: &mut WasmGame) -> ObjectId {
        begin_manual_payment_spell_with_cost(wasm, ManaCost::new().add_generic(1))
    }

    fn begin_manual_payment_spell_with_cost(wasm: &mut WasmGame, cost: ManaCost) -> ObjectId {
        let alice = PlayerId::from_index(0);
        let spell = CardDefinitionBuilder::new(CardId::new(), "Manual Payment Spell")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(cost)
            .build();
        let spell = wasm
            .game
            .create_object_from_definition(&spell, alice, Zone::Hand);
        let actions = compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state");
        let action_index = actions
            .iter()
            .position(|action| {
                matches!(action,
            LegalAction::CastSpell { spell_id, .. } if *spell_id == spell)
            })
            .unwrap();
        wasm.dispatch_live_priority_response(
            DecisionContext::Priority(PriorityContext::new(&wasm.game, alice, actions).expect("fixture has complete replacement state")),
            UiCommand::PriorityAction {
                action_index: Some(action_index),
                action_ref: None,
            },
        )
        .unwrap();
        assert!(matches!(
            wasm.pending_decision,
            Some(DecisionContext::ManaPayment(_))
        ));
        wasm.priority_state.pending_cast.as_ref().unwrap().spell_id
    }

    fn dispatch_manual_payment_command(wasm: &mut WasmGame, command: UiCommand) {
        let decision = wasm.pending_decision.take().unwrap();
        if wasm.pending_live_continuation.is_some() {
            wasm.dispatch_live_priority_continuation(decision, command)
                .unwrap();
        } else {
            wasm.dispatch_live_priority_response(decision, command)
                .unwrap();
        }
    }

    fn activate_manual_source(wasm: &mut WasmGame, source: ObjectId, ability_index: usize) {
        assert!(wasm.current_mana_payment_view().unwrap().mana_abilities.iter().any(
            |ability| ability.source_id == source.0.to_string() && ability.ability_index == ability_index
        ), "requested mana ability must be offered");
        dispatch_manual_payment_command(
            wasm,
            UiCommand::ManaPayment {
                response: ManaPaymentCommand::Activate {
                    source_id: source.0.to_string(),
                    ability_index,
                },
            },
        );
    }

    #[test]
    fn cancel_payment_restores_sacrificed_treasure_and_preannouncement_state() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, _) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let definition = CardDefinitionBuilder::new(CardId::new(), "Treasure")
            .card_types(vec![CardType::Artifact])
            .token()
            .parse_text("{T}, Sacrifice this artifact: Add {R}.")
            .unwrap();
        let treasure = wasm.game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let before_life = wasm.game.player(alice).unwrap().life;
        let before_pool = wasm.game.player(alice).unwrap().mana_pool.clone();
        let before_battlefield = wasm.game.battlefield.clone();
        let spell = begin_manual_payment_spell_with_cost(&mut wasm, ManaCost::new().add_generic(2));
        let spell_stable_id = wasm.game.object(spell).unwrap().stable_id;
        activate_manual_source(&mut wasm, treasure, 0);
        assert!(!wasm.game.battlefield.contains(&treasure));
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.red, 1);
        assert!(wasm.is_cancelable(), "sacrificing mana during an unfinished payment must leave the root action cancelable");
        wasm.cancel_decision().expect("cancel entire payment transaction");
        assert_eq!(wasm.game.battlefield, before_battlefield);
        wasm.game.object(treasure).expect("Treasure is restored");
        assert!(!wasm.game.is_tapped(treasure));
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool, before_pool);
        assert_eq!(wasm.game.player(alice).unwrap().life, before_life);
        assert!(wasm.game.player(alice).unwrap().hand.iter().any(|id| wasm.game.object(*id).is_some_and(|object| object.stable_id == spell_stable_id)));
        assert!(wasm.game.stack.is_empty());
        assert!(wasm.priority_state.pending_cast.is_none());
    }

    #[test]
    fn unfunded_announcement_opens_payment_and_manual_mana_fills_its_pips() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, mountain) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        // Two red pips and only one source: there is provably no full plan.
        let definition = CardDefinitionBuilder::new(CardId::new(), "Unfunded manual spell")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Red, ManaSymbol::Red]))
            .build();
        let spell = wasm.game.create_object_from_definition(&definition, alice, Zone::Hand);
        let ctx = ironsmith::game_loop::analyze_priority_context(&wasm.game, alice).unwrap();
        assert!(!ctx.actions.iter().any(|action| matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell)));
        let action = ironsmith::decision::compute_actions_assuming_mana_for_presentation(&wasm.game, alice, Some(spell)).unwrap()
            .into_iter().find(|action| matches!(action, LegalAction::CastSpell { .. })).unwrap();
        wasm.dispatch_live_priority_response(DecisionContext::Priority(ctx), UiCommand::PriorityAction {
            action_index: None, action_ref: Some(priority_action_ref(&action)),
        }).unwrap();
        let before = wasm.current_mana_payment_view().unwrap_or_else(|| panic!("unfunded cast should open payment; decision={:?}, cast={:?}", wasm.pending_decision, wasm.priority_state.pending_cast));
        assert!(!before.can_confirm);
        assert!(before.allocations.is_empty());
        activate_manual_source(&mut wasm, mountain, 0);
        let after = wasm.current_mana_payment_view().unwrap();
        assert_eq!(after.pool_before.red, 1, "manual mana enters the pool of the enclosing payment");
        assert!(!after.can_confirm, "one red mana cannot pay two red pips");
        // A second real source can now fund the remainder, and payment consumes
        // both floating mana units rather than losing the first activation.
        let second = wasm.game.create_object_from_definition(&ironsmith_registry_test::cards::definitions::basic_mountain(), alice, Zone::Battlefield);
        activate_manual_source(&mut wasm, second, 0);
        let ready = wasm.current_mana_payment_view().unwrap();
        assert!(ready.can_confirm);
        assert_eq!(ready.pool_before.red, 2);
        confirm_pending_mana_payment(&mut wasm);
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.red, 0);
        assert!(wasm.priority_state.pending_cast.is_none());
    }

    #[test]
    fn deferred_payment_options_preserve_confirmable_proposal() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, _) = manual_payment_fixture();
        let spell = begin_manual_payment_spell(&mut wasm);
        let eager = wasm.current_mana_payment_view().unwrap();
        assert!(eager.can_confirm);
        assert!(!eager.editor.activation_options.is_empty());
        wasm.mana_activation_inventory_cache.borrow_mut().take();
        wasm.set_deferred_mana_options(true);
        let immediate = wasm.current_mana_payment_view().unwrap();
        assert!(immediate.can_confirm);
        assert_eq!(immediate.plan_id, eager.plan_id);
        assert!(!immediate.editor.activation_options_complete);
        assert!(immediate.editor.activation_options.is_empty());
        assert!(!immediate.mana_abilities.is_empty(), "simple sources remain clickable before deferred options arrive");
        assert!(wasm.mana_activation_inventory_cache.borrow().is_none());
        let json = wasm.export_mana_payment_options_request(&immediate.request_hash, &immediate.plan_id).unwrap();
        let request: ironsmith::mana_payment::ManaPaymentRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(request.source, spell);
        let Some(DecisionContext::ManaPayment(context)) = wasm.pending_decision.as_ref() else { unreachable!() };
        assert_eq!(request, context.request);
        // Native analysis must retain the same pending payment request.
        let original = RuntimeSavepoint::capture(&wasm);
        let options = mana_activation_option_views(&wasm.game, &request).unwrap();
        assert_eq!(serde_json::to_value(options).unwrap(), serde_json::to_value(eager.editor.activation_options).unwrap());
        original.restore(&mut wasm);
        assert_eq!(wasm.export_mana_payment_options_request("stale", &immediate.plan_id).unwrap(), "null");
        confirm_pending_mana_payment(&mut wasm);
        assert!(wasm.priority_state.pending_cast.is_none());
    }

    #[test]
    fn deferred_prompt_funds_simple_payment_and_keeps_lands_clickable() {
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                ironsmith::game_loop::set_priority_analysis_deferred(self.0);
            }
        }
        let _guard = crate::test_id_counter_guard();
        let _restore = Restore(ironsmith::game_loop::priority_analysis_deferred());
        let (mut wasm, _) = manual_payment_fixture();
        for name in ["Mountain", "Swamp", "Swamp", "Forest", "Saruli Caretaker", "Saruli Caretaker", "Overgrown Battlement"] {
            wasm.add_card_to_zone(0, name.to_string(), "battlefield".to_string(), true).unwrap();
        }
        wasm.set_deferred_priority_analysis(true);
        wasm.set_deferred_mana_options(true);
        begin_manual_payment_spell_with_cost(&mut wasm, ManaCost::from_symbols(vec![ManaSymbol::Red]));
        let view = wasm.current_mana_payment_view().unwrap();
        assert!(view.can_confirm, "a single red pip with untapped Mountains opens funded");
        assert!(view.planning_complete, "a floor-scoring first plan needs no background ranking");
        assert!(
            view.mana_abilities.len() >= 2,
            "both Mountains stay clickable before deferred options arrive: {:?}",
            view.mana_abilities.iter().map(|ability| &ability.source_name).collect::<Vec<_>>()
        );
        confirm_pending_mana_payment(&mut wasm);
        assert!(wasm.priority_state.pending_cast.is_none());
    }

    #[test]
    fn manual_mana_payment_taps_source_and_returns_to_unpaid_spell() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, mountain) = manual_payment_fixture();
        let spell = begin_manual_payment_spell(&mut wasm);
        assert!(
            wasm.current_mana_payment_view()
                .unwrap()
                .mana_abilities
                .iter()
                .any(|ability| ability.source_id == mountain.0.to_string())
        );
        activate_manual_source(&mut wasm, mountain, 0);
        assert!(wasm.game.is_tapped(mountain));
        assert_eq!(
            wasm.game
                .player(PlayerId::from_index(0))
                .unwrap()
                .mana_pool
                .red,
            1
        );
        assert_eq!(
            wasm.priority_state.pending_cast.as_ref().unwrap().spell_id,
            spell
        );
        assert!(matches!(
            wasm.pending_decision,
            Some(DecisionContext::ManaPayment(_))
        ));
        assert!(
            wasm.current_mana_payment_view()
                .unwrap()
                .mana_abilities
                .is_empty()
        );
        confirm_pending_mana_payment(&mut wasm);
        assert!(wasm.priority_state.pending_cast.is_none());
        assert_eq!(
            wasm.game
                .player(PlayerId::from_index(0))
                .unwrap()
                .mana_pool
                .red,
            0
        );
    }

    #[test]
    fn manual_mana_payment_nested_mana_cost_resumes_parent_and_pays_once() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, mountain) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let filter = CardDefinitionBuilder::new(CardId::new(), "Manual Mana Filter")
            .card_types(vec![CardType::Artifact])
            .with_ability(ironsmith::ability::Ability::mana(
                ironsmith::cost::TotalCost::from_costs(vec![
                    ironsmith::costs::Cost::mana(ManaCost::new().add_generic(1)),
                    ironsmith::costs::Cost::tap(),
                    ironsmith::costs::Cost::life(1),
                ]),
                vec![ManaSymbol::Colorless, ManaSymbol::Colorless],
            ))
            .build();
        let filter = wasm
            .game
            .create_object_from_definition(&filter, alice, Zone::Battlefield);
        let spell = begin_manual_payment_spell(&mut wasm);
        activate_manual_source(&mut wasm, filter, 0);
        assert_eq!(
            wasm.current_mana_payment_view().unwrap().source_name,
            "Manual Mana Filter"
        );
        assert!(wasm.priority_state.pending_cast.is_some());
        assert!(
            wasm.current_mana_payment_view()
                .unwrap()
                .mana_abilities
                .iter()
                .all(|ability| ability.source_id != filter.0.to_string())
        );
        activate_manual_source(&mut wasm, mountain, 0);
        assert!(
            wasm.game.is_tapped(mountain),
            "nested taps should be visible before confirming the filter's cost"
        );
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.red, 1);
        assert_eq!(
            wasm.current_mana_payment_view().unwrap().source_name,
            "Manual Mana Filter"
        );
        confirm_pending_mana_payment(&mut wasm);
        assert_eq!(
            wasm.current_mana_payment_view().unwrap().source_name,
            "Manual Payment Spell"
        );
        assert_eq!(
            wasm.priority_state.pending_cast.as_ref().unwrap().spell_id,
            spell
        );
        let player = wasm.game.player(alice).unwrap();
        assert_eq!(player.life, 19);
        assert_eq!(player.mana_pool.red, 0);
        assert_eq!(player.mana_pool.colorless, 2);
        assert!(wasm.game.is_tapped(filter));
        assert!(wasm.game.is_tapped(mountain));
        confirm_pending_mana_payment(&mut wasm);
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.colorless, 1);
    }

    fn check_nested_mana_continuation(depth: usize, cancel_deepest: bool) {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, mountain) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let filters: Vec<_> = (0..depth).map(|index| {
            let definition = CardDefinitionBuilder::new(CardId::new(), format!("Nested mana filter {index}"))
                .card_types(vec![CardType::Artifact])
                .with_ability(ironsmith::ability::Ability::mana(
                    ironsmith::cost::TotalCost::from_costs(vec![
                        ironsmith::costs::Cost::mana(ManaCost::new().add_generic(1)),
                        ironsmith::costs::Cost::tap(), ironsmith::costs::Cost::life(1),
                    ]), vec![ManaSymbol::Colorless, ManaSymbol::Colorless],
                )).build();
            wasm.game.create_object_from_definition(&definition, alice, Zone::Battlefield)
        }).collect();
        let spell = begin_manual_payment_spell(&mut wasm);
        for (index, source) in filters.iter().enumerate() {
            activate_manual_source(&mut wasm, *source, 0);
            assert_eq!(wasm.current_mana_payment_view().unwrap().source_name, format!("Nested mana filter {index}"));
            assert_eq!(wasm.priority_state.pending_cast.as_ref().unwrap().spell_id, spell);
            assert_eq!(wasm.game.player(alice).unwrap().life, 20);
            assert!(filters.iter().all(|source| !wasm.game.is_tapped(*source)));
        }
        activate_manual_source(&mut wasm, mountain, 0);
        assert!(wasm.game.is_tapped(mountain), "completed child mana action must survive every unfinished ancestor");
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.red, 1);
        let paid_depth = if cancel_deepest {
            dispatch_manual_payment_command(&mut wasm, UiCommand::ManaPayment { response: ManaPaymentCommand::Cancel });
            assert!(wasm.game.is_tapped(mountain));
            assert!(!wasm.game.is_tapped(*filters.last().unwrap()));
            assert_eq!(wasm.game.player(alice).unwrap().life, 20);
            depth - 1
        } else { depth };
        for (paid, index) in (0..paid_depth).rev().enumerate() {
            assert_eq!(wasm.current_mana_payment_view().unwrap().source_name, format!("Nested mana filter {index}"));
            confirm_pending_mana_payment(&mut wasm);
            assert!(wasm.game.is_tapped(filters[index]));
            assert_eq!(wasm.game.player(alice).unwrap().life, 19 - paid as i32);
            assert_eq!(wasm.game.player(alice).unwrap().mana_pool.red, 0);
            assert_eq!(wasm.game.player(alice).unwrap().mana_pool.colorless, 2 + paid as u64);
            assert!(wasm.game.is_tapped(mountain));
        }
        assert_eq!(wasm.current_mana_payment_view().unwrap().source_name, "Manual Payment Spell");
        assert_eq!(wasm.priority_state.pending_cast.as_ref().unwrap().spell_id, spell);
        confirm_pending_mana_payment(&mut wasm);
        assert!(wasm.priority_state.pending_mana_ability.is_none());
        assert!(wasm.priority_state.pending_cast.is_none());
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.colorless, paid_depth as u64);
        assert_eq!(wasm.game.player(alice).unwrap().life, 20 - paid_depth as i32);
    }

    #[test]
    fn nested_mana_continuations_keep_three_levels_and_pay_each_once() {
        check_nested_mana_continuation(3, false);
    }

    #[test]
    fn nested_mana_continuations_cancel_only_the_unfinished_child() {
        check_nested_mana_continuation(3, true);
    }

    fn check_nested_exhaust_announcement(cancel: bool) {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, _) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let mut exhaust = |name: &str, costs, output| {
            let mut ability = ironsmith::ability::Ability::mana(ironsmith::cost::TotalCost::from_costs(costs), output);
            let ironsmith::ability::AbilityKind::Activated(activated) = &mut ability.kind else { unreachable!() };
            activated.additional_restrictions.push("Activate each exhaust ability only once.".to_string());
            let definition = CardDefinitionBuilder::new(CardId::new(), name)
                .card_types(vec![CardType::Artifact]).with_ability(ability).build();
            wasm.game.create_object_from_definition(&definition, alice, Zone::Battlefield)
        };
        let parent = exhaust("Exhaust mana parent", vec![
            ironsmith::costs::Cost::mana(ManaCost::new().add_generic(1)),
            ironsmith::costs::Cost::tap(), ironsmith::costs::Cost::life(1),
        ], vec![ManaSymbol::Colorless, ManaSymbol::Colorless]);
        let child = exhaust("Exhaust mana child", vec![ironsmith::costs::Cost::tap()], vec![ManaSymbol::Red]);
        let spell = begin_manual_payment_spell(&mut wasm);
        activate_manual_source(&mut wasm, parent, 0);
        assert_eq!(wasm.game.exhaust_ability_activation_count_this_turn(alice), 1, "Exhaust counts when activation begins, before mana payment");
        assert!(wasm.game.exhaust_ability_activated(parent, 0));
        assert_eq!(wasm.game.ability_activation_count_this_turn(parent, 0), 1);
        assert!(!wasm.game.is_tapped(parent));
        activate_manual_source(&mut wasm, child, 0);
        assert!(wasm.game.is_tapped(child));
        assert_eq!(wasm.game.exhaust_ability_activation_count_this_turn(alice), 2);
        if cancel {
            dispatch_manual_payment_command(&mut wasm, UiCommand::ManaPayment { response: ManaPaymentCommand::Cancel });
            assert!(!wasm.game.exhaust_ability_activated(parent, 0));
            assert!(!wasm.game.ability_activated_this_turn(parent, 0));
            assert_eq!(wasm.game.ability_activation_count_this_turn(parent, 0), 0);
            assert_eq!(wasm.game.exhaust_ability_activation_count_this_turn(alice), 1);
            assert!(wasm.game.exhaust_ability_activated(child, 0));
            assert!(wasm.game.is_tapped(child));
            assert!(!wasm.game.is_tapped(parent));
            assert_eq!(wasm.game.player(alice).unwrap().life, 20);
        } else {
            confirm_pending_mana_payment(&mut wasm);
            assert!(wasm.game.is_tapped(parent));
            assert_eq!(wasm.game.exhaust_ability_activation_count_this_turn(alice), 2);
            assert_eq!(wasm.game.ability_activation_count_this_turn(parent, 0), 1);
            assert_eq!(wasm.game.player(alice).unwrap().life, 19);
        }
        assert_eq!(wasm.current_mana_payment_view().unwrap().source_name, "Manual Payment Spell");
        assert_eq!(wasm.priority_state.pending_cast.as_ref().unwrap().spell_id, spell);
        confirm_pending_mana_payment(&mut wasm);
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.colorless, if cancel { 0 } else { 1 });
        assert!(wasm.game.turn_store.exhaust_activations_in_progress.is_empty());
        assert!(wasm.priority_state.pending_mana_parents.is_empty());
    }

    #[test]
    fn nested_mana_continuations_exhaust_counts_at_announcement_and_commits_once() {
        check_nested_exhaust_announcement(false);
    }

    #[test]
    fn nested_mana_continuations_exhaust_cancel_preserves_completed_child_announcement() {
        check_nested_exhaust_announcement(true);
    }

    #[test]
    fn manual_mana_payment_cancel_nested_cost_keeps_original_payment() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, mountain) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let filter = CardDefinitionBuilder::new(CardId::new(), "Cancel Mana Filter")
            .card_types(vec![CardType::Artifact])
            .with_ability(ironsmith::ability::Ability::mana(
                ironsmith::cost::TotalCost::mana(ManaCost::new().add_generic(1)),
                vec![ManaSymbol::Colorless, ManaSymbol::Colorless],
            ))
            .build();
        let filter = wasm
            .game
            .create_object_from_definition(&filter, alice, Zone::Battlefield);
        let spell = begin_manual_payment_spell(&mut wasm);
        activate_manual_source(&mut wasm, filter, 0);
        dispatch_manual_payment_command(
            &mut wasm,
            UiCommand::ManaPayment {
                response: ManaPaymentCommand::Cancel,
            },
        );
        assert_eq!(
            wasm.current_mana_payment_view().unwrap().source_name,
            "Manual Payment Spell"
        );
        assert_eq!(
            wasm.priority_state.pending_cast.as_ref().unwrap().spell_id,
            spell
        );
        assert!(!wasm.game.is_tapped(filter));
        assert!(!wasm.game.is_tapped(mountain));
    }

    #[test]
    fn manual_mana_payment_sacrifice_choice_returns_to_payment_without_double_costs() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, _) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let tower = wasm.game.create_object_from_definition(
            &ironsmith_registry_test::cards::definitions::phyrexian_tower(),
            alice,
            Zone::Battlefield,
        );
        let creature = CardDefinitionBuilder::new(CardId::new(), "Mana Sacrifice Candidate")
            .card_types(vec![CardType::Creature])
            .power_toughness(ironsmith::card::PowerToughness::fixed(1, 1))
            .build();
        let first = wasm
            .game
            .create_object_from_definition(&creature, alice, Zone::Battlefield);
        let second = wasm
            .game
            .create_object_from_definition(&creature, alice, Zone::Battlefield);
        let spell = begin_manual_payment_spell(&mut wasm);
        activate_manual_source(&mut wasm, tower, 1);
        assert!(
            wasm.current_mana_payment_view().is_none(),
            "the sacrifice decision replaces payment"
        );
        assert!(matches!(
            wasm.pending_decision,
            Some(DecisionContext::SelectObjects(_))
        ));
        dispatch_manual_payment_command(
            &mut wasm,
            UiCommand::SelectObjects {
                object_ids: vec![second.0],
                object_stable_ids: Vec::new(),
                object_hidden_refs: Vec::new(),
            },
        );
        assert_eq!(
            wasm.current_mana_payment_view().unwrap().source_name,
            "Manual Payment Spell"
        );
        assert_eq!(
            wasm.priority_state.pending_cast.as_ref().unwrap().spell_id,
            spell
        );
        assert!(wasm.game.battlefield.contains(&first));
        assert!(!wasm.game.battlefield.contains(&second));
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.black, 2);
        assert!(wasm.game.is_tapped(tower));
        assert!(
            wasm.priority_state
                .pending_cast
                .as_ref()
                .unwrap()
                .undo_locked_by_mana
        );
    }

    #[test]
    fn mana_inventory_cache_stays_with_diverged_runtime_branches() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, mountain) = manual_payment_fixture();
        begin_manual_payment_spell(&mut wasm);
        let original = serde_json::to_value(
            &wasm.current_mana_payment_view().unwrap().editor.activation_options,
        )
        .unwrap();
        let mut branch = RuntimeSavepoint::capture(&wasm);

        // Both branches make one mutation, so their revision-based cache keys
        // coincide even though their available mana abilities are different.
        std::sync::Arc::make_mut(&mut wasm.game.object_mut(mountain).unwrap().abilities).push(
            ironsmith::ability::Ability::mana(
                ironsmith::cost::TotalCost::from_costs(vec![ironsmith::costs::Cost::tap()]),
                vec![ManaSymbol::Green],
            ),
        );
        let green = wasm.current_mana_payment_view().unwrap();
        let green_options = serde_json::to_value(&green.editor.activation_options).unwrap();
        assert_ne!(
            green_options, original,
            "an ability change must invalidate the memo"
        );
        let (green_key, green_ptr) = {
            let cache = wasm.mana_activation_inventory_cache.borrow();
            let (key, options) = cache.as_ref().unwrap();
            (*key, options.as_ptr())
        };
        branch.exchange(&mut wasm);
        std::sync::Arc::make_mut(&mut wasm.game.object_mut(mountain).unwrap().abilities).push(
            ironsmith::ability::Ability::mana(
                ironsmith::cost::TotalCost::from_costs(vec![ironsmith::costs::Cost::tap()]),
                vec![ManaSymbol::Black],
            ),
        );
        let black = wasm.current_mana_payment_view().unwrap();
        let black_options = serde_json::to_value(&black.editor.activation_options).unwrap();
        assert_ne!(green_options, black_options);
        assert_eq!(
            wasm.mana_activation_inventory_cache.borrow().as_ref().unwrap().0,
            green_key
        );

        for _ in 0..3 {
            branch.exchange(&mut wasm);
            // Check before requesting a view: a switch must not discard work.
            assert_eq!(wasm.mana_activation_inventory_cache.borrow().as_ref().unwrap().1.as_ptr(), green_ptr);
            let payment = wasm.current_mana_payment_view().unwrap();
            assert_eq!(serde_json::to_value(&payment.editor.activation_options).unwrap(), green_options);
            assert_eq!(wasm.mana_activation_inventory_cache.borrow().as_ref().unwrap().1.as_ptr(), green_ptr);
            branch.exchange(&mut wasm);
            let payment = wasm.current_mana_payment_view().unwrap();
            assert_eq!(serde_json::to_value(&payment.editor.activation_options).unwrap(), black_options);
        }
    }

    #[test]
    fn mana_inventory_cache_survives_copy_and_invalidates_after_payment() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, mountain) = manual_payment_fixture();
        let spell = begin_manual_payment_spell(&mut wasm);
        let before = wasm.current_mana_payment_view().unwrap();
        assert!(!before.editor.activation_options.is_empty());
        let branch = RuntimeSavepoint::capture(&wasm);
        let copy = branch.clone();

        activate_manual_source(&mut wasm, mountain, 0);
        assert!(wasm.current_mana_payment_view().unwrap().editor.activation_options.is_empty());
        copy.restore(&mut wasm);
        let inventory_ptr = wasm.mana_activation_inventory_cache.borrow().as_ref().unwrap().1.as_ptr();
        let restored = wasm.current_mana_payment_view().unwrap();
        assert_eq!(serde_json::to_value(&restored.editor.activation_options).unwrap(),
            serde_json::to_value(&before.editor.activation_options).unwrap());
        assert_eq!(wasm.mana_activation_inventory_cache.borrow().as_ref().unwrap().1.as_ptr(), inventory_ptr);

        // Restoring a cached view must also retain the live cast continuation.
        activate_manual_source(&mut wasm, mountain, 0);
        assert!(wasm.current_mana_payment_view().unwrap().editor.activation_options.is_empty());
        confirm_pending_mana_payment(&mut wasm);
        assert!(wasm.priority_state.pending_cast.is_none());
        assert!(wasm.game.stack.iter().any(|entry| entry.object_id == spell));
        assert!(wasm.current_mana_payment_view().is_none());
        assert!(wasm.mana_activation_inventory_cache.borrow().is_none());
    }

    #[test]
    fn manual_mana_payment_excludes_abilities_that_do_not_cover_remaining_pips() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, mountain) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let filter = CardDefinitionBuilder::new(CardId::new(), "Wrong Color Filter")
            .card_types(vec![CardType::Artifact])
            .with_ability(ironsmith::ability::Ability::mana(
                ironsmith::cost::TotalCost::mana(ManaCost::from_symbols(vec![ManaSymbol::Red])),
                vec![ManaSymbol::Colorless],
            ))
            .build();
        let filter = wasm
            .game
            .create_object_from_definition(&filter, alice, Zone::Battlefield);
        let spell = begin_manual_payment_spell_with_cost(
            &mut wasm,
            ManaCost::from_symbols(vec![ManaSymbol::Red]),
        );
        let payment = wasm.current_mana_payment_view().unwrap();
        assert!(payment.mana_abilities.iter().all(|a| a.source_id != filter.0.to_string()));
        assert!(payment.mana_abilities.iter().any(|a| a.source_id == mountain.0.to_string()));
        activate_manual_source(&mut wasm, mountain, 0);
        // CR 605.3a: once floating mana covers the cost, every activatable
        // mana ability is offered again (the filter can spend the floating R).
        assert!(wasm.current_mana_payment_view().unwrap().mana_abilities.iter()
            .all(|a| a.source_id != mountain.0.to_string()), "the tapped Mountain is spent");
        assert_eq!(wasm.priority_state.pending_cast.as_ref().unwrap().spell_id, spell);
        confirm_pending_mana_payment(&mut wasm);
        assert!(wasm.priority_state.pending_cast.is_none());
    }

    #[test]
    fn manual_mana_payment_filters_each_ability_and_rechecks_pool_coverage() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, mountain) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let dual = CardDefinitionBuilder::new(CardId::new(), "Two Mana Abilities")
            .card_types(vec![CardType::Artifact])
            .with_ability(ironsmith::ability::Ability::mana(
                ironsmith::cost::TotalCost::from_costs(vec![ironsmith::costs::Cost::tap()]),
                vec![ManaSymbol::Red],
            ))
            .with_ability(ironsmith::ability::Ability::mana(
                ironsmith::cost::TotalCost::from_costs(vec![ironsmith::costs::Cost::tap()]),
                vec![ManaSymbol::Green],
            ))
            .build();
        let dual = wasm.game.create_object_from_definition(&dual, alice, Zone::Battlefield);
        begin_manual_payment_spell_with_cost(&mut wasm,
            ManaCost::from_symbols(vec![ManaSymbol::Red, ManaSymbol::Green]));
        assert_eq!(wasm.current_mana_payment_view().unwrap().mana_abilities.len(), 3);
        activate_manual_source(&mut wasm, mountain, 0);
        let abilities = wasm.current_mana_payment_view().unwrap().mana_abilities;
        assert_eq!(abilities.len(), 1);
        assert_eq!(abilities[0].source_id, dual.0.to_string());
        assert_eq!(abilities[0].ability_index, 1);
        activate_manual_source(&mut wasm, dual, 1);
        assert!(wasm.current_mana_payment_view().unwrap().mana_abilities.is_empty());
        confirm_pending_mana_payment(&mut wasm);
        assert!(wasm.priority_state.pending_cast.is_none());
    }

    #[test]
    fn payment_editor_exact_color_is_a_proposal_until_confirmation() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, mountain) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let prism = CardDefinitionBuilder::new(CardId::new(), "Editable Prism")
            .card_types(vec![CardType::Artifact])
            .with_ability(ironsmith::ability::Ability::mana_with_effects(
                ironsmith::cost::TotalCost::free(),
                vec![ironsmith::effect::Effect::add_mana_of_any_color_restricted(
                    1,
                    vec![Color::Blue, Color::Black],
                )],
            ))
            .build();
        let prism = wasm
            .game
            .create_object_from_definition(&prism, alice, Zone::Battlefield);
        begin_manual_payment_spell(&mut wasm);
        let before = wasm.current_mana_payment_view().unwrap();
        let option = before
            .editor
            .activation_options
            .iter()
            .find(|option| {
                option.source_id == prism.0.to_string()
                    && option.color_restriction == Some(vec!["black".to_string()])
            })
            .expect("the exact black output should be offered");
        assert_eq!(option.expected_mana.black, 1);
        dispatch_manual_payment_command(
            &mut wasm,
            UiCommand::ManaPayment {
                response: ManaPaymentCommand::Replan {
                    required_source_ids: vec![],
                    required_activations: vec![ManaPaymentActivationCommand {
                        source_id: prism.0.to_string(),
                        ability_index: option.ability_index,
                        color_restriction: Some(vec!["black".to_string()]),
                    }],
                    required_alternatives: vec![],
                    excluded_source_ids: vec![mountain.0.to_string()],
                    preserved_source_ids: vec![],
                    prefer_life: false,
                    required_life_pips: vec![],
                    x_allocation: None,
                    actual_mana_allocation: None,
                },
            },
        );
        let edited = wasm.current_mana_payment_view().unwrap();
        assert_eq!(edited.editor.transaction_id, before.editor.transaction_id);
        assert_ne!(edited.request_hash, before.request_hash);
        assert_eq!(edited.planned_sources.len(), 1);
        assert_eq!(edited.planned_sources[0].source_id, prism.0.to_string());
        assert_eq!(edited.planned_sources[0].color_restriction, vec!["black"]);
        assert!(
            !wasm.game.is_tapped(prism),
            "replanning must not activate a source"
        );
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.total(), 0);
        confirm_pending_mana_payment(&mut wasm);
        assert!(
            wasm.priority_state.pending_cast.is_none(),
            "the exact color must not prompt again"
        );
        assert!(wasm.game.is_tapped(prism));
        assert!(!wasm.game.is_tapped(mountain));
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.total(), 0);
    }

    #[test]
    fn payment_editor_life_choices_exclude_already_announced_life_only_pips() {
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, _) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let cost = ManaCost::from_pips(vec![
            vec![ManaSymbol::Life(2)],
            vec![ManaSymbol::Black, ManaSymbol::Life(2)],
        ]);
        let source = wasm.game.new_object_id();
        let request = ironsmith::mana_payment::ManaPaymentRequest::new(
            alice,
            source,
            ironsmith::costs::PaymentReason::CastSpell,
            cost,
        );
        let plan = ironsmith::mana_payment::plan_first_mana_payment(&wasm.game, &request).unwrap();
        let pending = ironsmith::mana_payment::PendingManaPayment::new(request, plan);
        let view = mana_payment_editor_view(&wasm.game, &pending, &[]);
        assert_eq!(view.life_options.len(), 1);
        assert_eq!(view.life_options[0].life, 2);
    }

    #[test]
    fn compiled_krrik_payment_editor_offers_life_and_commits_it() {
        use ironsmith::ability::Ability;
        use ironsmith::static_abilities::StaticAbility;
        let _guard = crate::test_id_counter_guard();
        let (mut wasm, _) = manual_payment_fixture();
        let alice = PlayerId::from_index(0);
        let helper = CardDefinitionBuilder::new(CardId::new(), "Compiled life permission")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::static_ability(StaticAbility::from_model(
                ironsmith::static_abilities::CompiledStaticAbility::mana_may_be_paid_with_life(ManaSymbol::Black, 2),
            )))
            .build();
        wasm.game
            .create_object_from_definition(&helper, alice, Zone::Battlefield);
        let spell = begin_manual_payment_spell_with_cost(
            &mut wasm,
            ManaCost::from_symbols(vec![ManaSymbol::Black]),
        );
        let Some(DecisionContext::ManaPayment(payment)) = wasm.pending_decision.as_ref() else {
            panic!("casting must open the payment editor");
        };
        let pending = ironsmith::mana_payment::PendingManaPayment::new(
            payment.request.clone(),
            payment.plan.clone(),
        );
        let view = mana_payment_editor_view(&wasm.game, &pending, &[]);
        assert_eq!(view.life_options.len(), 1);
        assert_eq!(view.life_options[0].life, 2);
        assert_eq!(wasm.game.player(alice).unwrap().life, 20);
        // Replan through the same command as the pip menu before confirming.
        dispatch_manual_payment_command(
            &mut wasm,
            UiCommand::ManaPayment {
                response: ManaPaymentCommand::Replan {
                    required_source_ids: vec![],
                    required_activations: vec![],
                    required_alternatives: vec![],
                    excluded_source_ids: vec![],
                    preserved_source_ids: vec![],
                    prefer_life: false,
                    required_life_pips: vec![0],
                    x_allocation: None,
                    actual_mana_allocation: None,
                },
            },
        );
        confirm_pending_mana_payment(&mut wasm);
        assert_eq!(wasm.game.player(alice).unwrap().life, 18);
        assert!(wasm.game.stack.iter().any(|entry| entry.object_id == spell));
    }

    fn dispatch_pass_priority(wasm: &mut WasmGame) {
        dispatch_priority_action_matching(wasm, |action| {
            matches!(action, LegalAction::PassPriority)
        });
    }

    fn dispatch_select_option(wasm: &mut WasmGame, option_index: usize) {
        let pending_ctx = wasm
            .pending_decision
            .take()
            .expect("expected pending select-options decision");
        let DecisionContext::SelectOptions(_) = &pending_ctx else {
            panic!("expected select-options decision, got {pending_ctx:?}");
        };
        wasm.dispatch_live_priority_response(
            pending_ctx,
            UiCommand::SelectOptions {
                option_indices: vec![option_index],
            },
        )
        .expect("select option should dispatch");
    }

    fn dispatch_select_options_until_priority(wasm: &mut WasmGame) {
        for _ in 0..8 {
            if matches!(wasm.pending_decision, Some(DecisionContext::Priority(_))) {
                return;
            }
            if matches!(
                wasm.pending_decision,
                Some(DecisionContext::SelectOptions(_))
            ) {
                dispatch_select_option(wasm, 0);
                continue;
            }
            break;
        }
    }

    #[test]
    fn standalone_black_lotus_color_choice_returns_to_priority() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.turn_number = 1;
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner = Some(ironsmith::turn_runner::TurnRunner::from_state_for_sync(
            ironsmith::turn_runner::TurnState::FirstMainPriority,
        ));
        wasm.runner_awaiting_priority = true;
        wasm.priority_state.seed_priority_tracker_for_test(0, 2);

        let lotus = ObjectId(
            wasm.add_card_to_zone(
                0,
                "Black Lotus".to_string(),
                "Battlefield".to_string(),
                true,
            )
            .expect("Black Lotus should load"),
        );
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
            alice,
            compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
        ).expect("fixture has complete replacement state")));

        wasm.priority_epoch_checkpoint = Some(wasm.capture_replay_checkpoint());

        dispatch_priority_action_matching(
            &mut wasm,
            |action| matches!(action, LegalAction::ActivateManaAbility { source, .. } if *source == lotus),
        );
        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Colors(ctx)) => assert_eq!(ctx.player, alice),
            other => panic!("expected Black Lotus color decision, got {other:?}"),
        }

        dispatch_decision_select_option(&mut wasm, 2);

        let pool = &wasm
            .game
            .player(alice)
            .expect("Alice should exist")
            .mana_pool;
        assert_eq!(pool.black, 3, "Black Lotus should add three black mana");
        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Priority(priority)) => assert_eq!(priority.player, alice),
            other => panic!("expected priority after Black Lotus color choice, got {other:?}"),
        }
        assert!(!wasm.is_cancelable(), "completed sacrifice mana must not become undoable");
        assert!(
            wasm.pending_live_continuation.is_none(),
            "completed Black Lotus mana ability should not keep a replay continuation"
        );
    }

    fn dispatch_decision_select_option(wasm: &mut WasmGame, option_index: usize) {
        let pending_ctx = wasm
            .pending_decision
            .take()
            .expect("expected pending decision");
        let command = UiCommand::SelectOptions {
            option_indices: vec![option_index],
        };
        if wasm.pending_live_continuation.is_some() {
            wasm.dispatch_live_priority_continuation(pending_ctx, command)
                .expect("live continuation decision should dispatch");
        } else if wasm.decision_uses_live_priority_response(&pending_ctx) {
            wasm.dispatch_live_priority_response(pending_ctx, command)
                .expect("live priority decision should dispatch");
        } else {
            panic!("pending decision is not dispatchable in live flow: {pending_ctx:?}");
        }
    }

    fn object_names(game: &GameState, ids: &[ObjectId]) -> Vec<String> {
        ids.iter()
            .filter_map(|&id| game.object(id).map(|object| object.name.to_string()))
            .collect()
    }

    #[test]
    fn hidden_reveal_without_recompute_preserves_priority_decision() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        wasm.game.turn.active_player = bob;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.turn_number = 2;
        wasm.game.turn.phase = Phase::Beginning;
        wasm.game.turn.step = Some(Step::Draw);
        wasm.runner = Some(ironsmith::turn_runner::TurnRunner::from_state_for_sync(
            ironsmith::turn_runner::TurnState::DrawPriority,
        ));
        wasm.runner_awaiting_priority = true;
        wasm.priority_state.seed_priority_tracker_for_test(1, 2);
        wasm.game
            .create_hidden_card_placeholder(alice, Zone::Hand, 7, "alice-slot-7".to_string());
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
            alice,
            compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
        ).expect("fixture has complete replacement state")));

        wasm.reveal_hidden_slot_input(RevealHiddenSlotInput {
            owner: 0,
            slot: 7,
            card_name: "Mountain".to_string(),
            commitment: Some("alice-slot-7".to_string()),
            recompute_decision: false,
        })
        .expect("hidden reveal should succeed");

        assert_eq!(wasm.game.turn.priority_player, Some(alice));
        assert_eq!(wasm.game.turn.step, Some(Step::Draw));
        assert_eq!(wasm.priority_state.priority_tracker_snapshot(), (1, 2));
        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Priority(priority)) => assert_eq!(priority.player, alice),
            other => panic!("expected preserved priority decision, got {other:?}"),
        }
    }

    #[test]
    fn hidden_reveal_without_recompute_rebuilds_stale_priority_decision() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        wasm.game.turn.active_player = bob;
        wasm.game.turn.priority_player = Some(bob);
        wasm.game.turn.turn_number = 2;
        wasm.game.turn.phase = Phase::Beginning;
        wasm.game.turn.step = Some(Step::Draw);
        wasm.runner = Some(ironsmith::turn_runner::TurnRunner::from_state_for_sync(
            ironsmith::turn_runner::TurnState::DrawPriority,
        ));
        wasm.runner_awaiting_priority = true;
        wasm.priority_state.seed_priority_tracker_for_test(0, 2);
        wasm.game
            .create_hidden_card_placeholder(bob, Zone::Hand, 7, "bob-slot-7".to_string());
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
            alice,
            compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
        ).expect("fixture has complete replacement state")));

        wasm.reveal_hidden_slot_input(RevealHiddenSlotInput {
            owner: 1,
            slot: 7,
            card_name: "Mountain".to_string(),
            commitment: Some("bob-slot-7".to_string()),
            recompute_decision: false,
        })
        .expect("hidden reveal should succeed");

        assert_eq!(wasm.game.turn.priority_player, Some(bob));
        assert_eq!(wasm.game.turn.step, Some(Step::Draw));
        assert_eq!(wasm.priority_state.priority_tracker_snapshot(), (0, 2));
        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Priority(priority)) => assert_eq!(priority.player, bob),
            other => panic!("expected rebuilt priority decision, got {other:?}"),
        }
    }

    #[test]
    fn post_resolution_hidden_reveals_do_not_advance_priority_after_selvala() {
        // The native debug session/stack-resolution fixture exceeds the
        // default test-thread stack. This does not change WASM stack sizing.
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(selvala_stack_resolution_preserves_priority)
            .expect("spawn Selvala fixture")
            .join()
            .expect("Selvala fixture should pass");
    }

    fn selvala_stack_resolution_preserves_priority() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.turn_number = 1;
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner = Some(ironsmith::turn_runner::TurnRunner::from_state_for_sync(
            ironsmith::turn_runner::TurnState::FirstMainPriority,
        ));
        wasm.runner_awaiting_priority = true;
        wasm.priority_state.seed_priority_tracker_for_test(0, 2);

        let selvala = CardDefinitionBuilder::new(CardId::new(), "Selvala, Explorer Returned")
            .card_types(vec![CardType::Creature])
            .power_toughness(ironsmith::card::PowerToughness::fixed(2, 4))
            .parse_text(
                "{T}: Each player reveals the top card of their library. For each nonland card revealed this way, add {G} and you gain 1 life. Then each player draws a card.",
            )
            .expect("Selvala parley ability should parse");
        let selvala_id =
            wasm.game
                .create_object_from_definition(&selvala, alice, Zone::Battlefield);
        wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Library,
            0,
            "alice-slot-0".to_string(),
        );
        wasm.game
            .create_hidden_card_placeholder(bob, Zone::Library, 0, "bob-slot-0".to_string());
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
            alice,
            compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
        ).expect("fixture has complete replacement state")));

        dispatch_priority_action_matching(&mut wasm, |action| {
            matches!(
                action,
                LegalAction::ActivateAbility { source, .. } if *source == selvala_id
            )
        });

        // CR 605.1a: drawing makes this an ordinary activated ability. No
        // cards are consulted and no mana is added until both players pass.
        assert_eq!(wasm.game.stack.len(), 1);
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.green, 0);
        dispatch_pass_priority(&mut wasm);
        dispatch_pass_priority(&mut wasm);

        // Hidden libraries suspend resolution until each public opening is supplied.
        for (owner, card_name, commitment) in [(0, "Black Lotus", "alice-slot-0"), (1, "Selvala, Explorer Returned", "bob-slot-0")] {
            let Some(DecisionContext::SelectObjects(objects)) = wasm.pending_decision.as_ref() else {
                panic!("expected library reveal: {:?}", wasm.pending_decision);
            };
            let id = objects.candidates[0].id;
            wasm.reveal_hidden_slot_input(RevealHiddenSlotInput {
                owner, slot: 0, card_name: card_name.into(), commitment: Some(commitment.into()), recompute_decision: false,
            }).expect("open consulted card");
            dispatch_manual_payment_command(&mut wasm, UiCommand::SelectObjects {
                object_ids: vec![id.0], object_stable_ids: Vec::new(), object_hidden_refs: Vec::new(),
            });
        }
        decline_hand_reveal_windows(&mut wasm);
        assert_eq!(wasm.game.player(alice).unwrap().mana_pool.green, 2);
        let green_before_reveals = wasm
            .game
            .player(alice)
            .expect("Alice should exist")
            .mana_pool
            .green;
        assert_eq!(wasm.game.turn.phase, Phase::FirstMain);
        assert_eq!(wasm.game.turn.priority_player, Some(alice));
        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Priority(priority)) => assert_eq!(priority.player, alice),
            other => panic!("expected Alice priority after Selvala activation, got {other:?}"),
        }
        assert!(
            wasm.pending_live_continuation.is_none(),
            "ordinary priority after a completed ability should not keep a replay continuation"
        );

        wasm.reveal_hidden_slot_input(RevealHiddenSlotInput {
            owner: 0,
            slot: 0,
            card_name: "Black Lotus".to_string(),
            commitment: Some("alice-slot-0".to_string()),
            recompute_decision: false,
        })
        .expect("Alice's revealed card should open");
        wasm.reveal_hidden_slot_input(RevealHiddenSlotInput {
            owner: 1,
            slot: 0,
            card_name: "Selvala, Explorer Returned".to_string(),
            commitment: Some("bob-slot-0".to_string()),
            recompute_decision: false,
        })
        .expect("Bob's revealed card should open");

        assert_eq!(wasm.game.turn.phase, Phase::FirstMain);
        assert_eq!(wasm.game.turn.step, None);
        assert_eq!(wasm.game.turn.priority_player, Some(alice));
        assert_eq!(
            wasm.game
                .player(alice)
                .expect("Alice should exist")
                .mana_pool
                .green,
            green_before_reveals,
            "opening revealed cards must not consume floating mana"
        );
        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Priority(priority)) => assert_eq!(priority.player, alice),
            other => {
                panic!("expected Alice priority after post-resolution openings, got {other:?}")
            }
        }
    }

    #[test]
    fn ui_state_rebuilds_stale_priority_decision_before_exposing_actions() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        wasm.game.turn.active_player = bob;
        wasm.game.turn.priority_player = Some(bob);
        wasm.game.turn.turn_number = 2;
        wasm.game.turn.phase = Phase::Beginning;
        wasm.game.turn.step = Some(Step::Draw);
        wasm.runner = Some(ironsmith::turn_runner::TurnRunner::from_state_for_sync(
            ironsmith::turn_runner::TurnState::DrawPriority,
        ));
        wasm.runner_awaiting_priority = true;
        wasm.priority_state.seed_priority_tracker_for_test(0, 2);
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
            alice,
            compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
        ).expect("fixture has complete replacement state")));

        wasm.ui_state()
            .expect("uiState should repair stale priority before snapshotting");

        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Priority(priority)) => assert_eq!(priority.player, bob),
            other => panic!("expected rebuilt priority decision, got {other:?}"),
        }
    }

    #[test]
    fn live_action_error_restore_returns_to_pre_cast_priority_state() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);

        let alice = PlayerId::from_index(0);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner_awaiting_priority = true;

        let colorless_rock = CardDefinitionBuilder::new(CardId::new(), "Colorless Rock")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(1)]]))
            .card_types(vec![CardType::Artifact])
            .parse_text("{T}: Add {C}{C}.")
            .expect("colorless mana rock should parse");
        let rock_id =
            wasm.game
                .create_object_from_definition(&colorless_rock, alice, Zone::Battlefield);

        let white_spell = CardDefinitionBuilder::new(CardId::new(), "White Probe")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::White]]))
            .card_types(vec![CardType::Sorcery])
            .build();
        let hand_spell_id =
            wasm.game
                .create_object_from_definition(&white_spell, alice, Zone::Hand);

        let pre_cast_checkpoint = wasm.capture_replay_checkpoint();
        let stack_spell_id = wasm
            .game
            .move_object(hand_spell_id, Zone::Stack, EventCause::effect())
            .expect("spell should move to stack for staged cast");

        let mut pending = PendingCast::new(
            stack_spell_id,
            Zone::Hand,
            alice,
            ProvNodeId::default(),
            CastStage::PayingMana,
            None,
            Vec::new(),
            CastingMethod::Normal,
            OptionalCostsPaid::new(0),
            None,
            stack_spell_id,
        );
        pending.display_mana_pips = vec![vec![ManaSymbol::White]];
        wasm.priority_state.pending_cast = Some(pending);
        wasm.pending_action_checkpoint = Some(pre_cast_checkpoint.clone());
        wasm.pending_decision = Some(DecisionContext::SelectOptions(
            ironsmith::decisions::context::SelectOptionsContext::new(
                alice,
                Some(stack_spell_id),
                "Confirm payment for White Probe",
                vec![SelectableOption::new(0, "Confirm payment")],
                1,
                1,
            ),
        ));

        wasm.restore_live_action_chain_to_checkpoint(pre_cast_checkpoint)
            .expect("rollback should return to a decision");

        assert!(
            wasm.priority_state.pending_cast.is_none(),
            "failed payment should clear the staged cast"
        );
        assert!(
            wasm.pending_action_checkpoint.is_none(),
            "failed payment rollback should clear the action checkpoint"
        );
        assert!(
            wasm.game.object(stack_spell_id).is_none(),
            "rolled-back stack object should not remain in the live game"
        );
        assert_eq!(
            wasm.game
                .object(hand_spell_id)
                .expect("original hand spell should be restored")
                .zone,
            Zone::Hand
        );
        assert!(
            !wasm.game.is_tapped(rock_id),
            "mana source activation should be undone by the rollback"
        );
        assert!(
            matches!(wasm.pending_decision, Some(DecisionContext::Priority(_))),
            "rollback should return to a normal priority decision"
        );
    }

    #[test]
    fn tainted_pact_live_resolution_prompt_can_put_first_card_into_hand() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);

        let alice = PlayerId::from_index(0);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner_awaiting_priority = true;

        let tainted_pact = CardDefinitionBuilder::new(CardId::new(), "Tainted Pact")
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Black],
            ]))
            .card_types(vec![CardType::Instant])
            .parse_text(
                "Exile the top card of your library. You may put that card into your hand unless it has the same name as another card exiled this way. Repeat this process until you put a card into your hand or you exile two cards with the same name, whichever comes first.",
            )
            .expect("Tainted Pact should parse");
        let spell = wasm
            .game
            .create_object_from_definition(&tainted_pact, alice, Zone::Hand);
        if let Some(player) = wasm.game.player_mut(alice) {
            player.mana_pool.add(ManaSymbol::Colorless, 1);
            player.mana_pool.add(ManaSymbol::Black, 1);
        }
        let second = CardDefinitionBuilder::new(CardId::new(), "Second Card")
            .card_types(vec![CardType::Artifact])
            .build();
        let first = CardDefinitionBuilder::new(CardId::new(), "First Card")
            .card_types(vec![CardType::Artifact])
            .build();
        wasm.game
            .create_object_from_definition(&second, alice, Zone::Library);
        wasm.game
            .create_object_from_definition(&first, alice, Zone::Library);

        wasm.priority_epoch_checkpoint = Some(wasm.capture_replay_checkpoint());
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
            alice,
            compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
        ).expect("fixture has complete replacement state")));

        dispatch_priority_action_matching(
            &mut wasm,
            |action| matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell),
        );
        dispatch_select_options_until_priority(&mut wasm);
        dispatch_pass_priority(&mut wasm);
        dispatch_pass_priority(&mut wasm);

        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Boolean(ctx)) => {
                assert!(
                    ctx.description.to_ascii_lowercase().contains("first card"),
                    "expected first Tainted Pact prompt, got {:?}",
                    ctx.description
                );
            }
            other => panic!("expected first Tainted Pact boolean prompt, got {other:?}"),
        }

        wasm.finish_hidden_card_reveal(false)
            .expect("post-resolution hidden opening should preserve the Tainted Pact prompt");
        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Boolean(ctx)) => {
                assert!(
                    ctx.description.to_ascii_lowercase().contains("first card"),
                    "hidden opening should not clear the first Tainted Pact prompt, got {:?}",
                    ctx.description
                );
            }
            other => panic!("expected Tainted Pact prompt after hidden reveal, got {other:?}"),
        }
        assert!(
            wasm.pending_live_continuation.is_some(),
            "hidden opening must preserve the live resolution continuation"
        );

        dispatch_decision_select_option(&mut wasm, 1);

        let player = wasm.game.player(alice).expect("Alice should exist");
        let hand_names = object_names(&wasm.game, &player.hand);
        let graveyard_names = object_names(&wasm.game, &player.graveyard);
        let exile_names = object_names(&wasm.game, &wasm.game.exile);

        assert!(
            hand_names.iter().any(|name| name == "First Card"),
            "accepting the first Tainted Pact card should put it into hand; hand={hand_names:?}"
        );
        assert!(
            graveyard_names.iter().any(|name| name == "Tainted Pact"),
            "Tainted Pact should finish resolving into graveyard; graveyard={graveyard_names:?}"
        );
        assert!(
            !exile_names.iter().any(|name| name == "Tainted Pact"),
            "Tainted Pact itself should not be exiled; exile={exile_names:?}"
        );
        assert!(
            !exile_names.iter().any(|name| name == "First Card"),
            "accepted Tainted Pact card should leave exile; exile={exile_names:?}"
        );
    }

    #[test]
    fn tainted_pact_declining_revealed_unique_card_continues_to_next_prompt() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);

        let alice = PlayerId::from_index(0);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner_awaiting_priority = true;

        let tainted_pact = CardDefinitionBuilder::new(CardId::new(), "Tainted Pact")
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Black],
            ]))
            .card_types(vec![CardType::Instant])
            .parse_text(
                "Exile the top card of your library. You may put that card into your hand unless it has the same name as another card exiled this way. Repeat this process until you put a card into your hand or you exile two cards with the same name, whichever comes first.",
            )
            .expect("Tainted Pact should parse");
        let spell = wasm
            .game
            .create_object_from_definition(&tainted_pact, alice, Zone::Hand);
        if let Some(player) = wasm.game.player_mut(alice) {
            player.mana_pool.add(ManaSymbol::Colorless, 1);
            player.mana_pool.add(ManaSymbol::Black, 1);
        }
        wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Library,
            0,
            "alice-slot-0".to_string(),
        );
        wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Library,
            1,
            "alice-slot-1".to_string(),
        );

        wasm.priority_epoch_checkpoint = Some(wasm.capture_replay_checkpoint());
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
            alice,
            compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
        ).expect("fixture has complete replacement state")));

        dispatch_priority_action_matching(
            &mut wasm,
            |action| matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell),
        );
        dispatch_select_options_until_priority(&mut wasm);
        dispatch_pass_priority(&mut wasm);
        dispatch_pass_priority(&mut wasm);

        wasm.reveal_hidden_slot_input(RevealHiddenSlotInput {
            owner: 0,
            slot: 1,
            card_name: "Tainted Pact".to_string(),
            commitment: Some("alice-slot-1".to_string()),
            recompute_decision: false,
        })
        .expect("first exiled card should reveal as Tainted Pact");

        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Boolean(ctx)) => {
                assert!(
                    ctx.description.to_ascii_lowercase().contains("hidden card")
                        || ctx
                            .description
                            .to_ascii_lowercase()
                            .contains("tainted pact"),
                    "expected first Tainted Pact prompt, got {:?}",
                    ctx.description
                );
            }
            other => panic!("expected first Tainted Pact boolean prompt, got {other:?}"),
        }

        dispatch_decision_select_option(&mut wasm, 0);

        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Boolean(ctx)) => {
                assert!(
                    ctx.description.to_ascii_lowercase().contains("hidden card"),
                    "declining a unique first card should continue to a second prompt, got {:?}",
                    ctx.description
                );
            }
            other => panic!("expected second Tainted Pact prompt after declining, got {other:?}"),
        }

        wasm.reveal_hidden_slot_input(RevealHiddenSlotInput {
            owner: 0,
            slot: 0,
            card_name: "Swamp".to_string(),
            commitment: Some("alice-slot-0".to_string()),
            recompute_decision: false,
        })
        .expect("second exiled card should reveal as Swamp");

        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::Boolean(ctx)) => {
                assert!(
                    ctx.description.to_ascii_lowercase().contains("swamp"),
                    "revealing the second unique card should preserve the choice prompt, got {:?}",
                    ctx.description
                );
            }
            other => panic!("expected second Tainted Pact prompt after revealing, got {other:?}"),
        }
    }

    #[test]
    fn generated_tapped_lands_do_not_make_two_mana_creature_castable() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);

        let alice = PlayerId::from_index(0);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner_awaiting_priority = true;

        let lush_portico = ObjectId(
            wasm.add_card_to_zone(
                0,
                "Lush Portico".to_string(),
                "Battlefield".to_string(),
                true,
            )
            .expect("Lush Portico should load"),
        );
        let plains = ObjectId(
            wasm.add_card_to_zone(0, "Plains".to_string(), "Battlefield".to_string(), true)
                .expect("Plains should load"),
        );
        let spell = ObjectId(
            wasm.add_card_to_hand(0, "Charismatic Conqueror".to_string())
                .expect("Charismatic Conqueror should load"),
        );

        wasm.game.tap(lush_portico);
        wasm.game.tap(plains);
        wasm.game.empty_mana_pools().expect("test mana pools should empty");
        wasm.recompute_ui_decision()
            .expect("priority decision should rebuild");

        let Some(DecisionContext::Priority(priority)) = wasm.pending_decision.as_ref() else {
            panic!("expected priority decision");
        };
        let advertised_cast = priority.actions.iter().any(|action| {
            matches!(
                action,
                LegalAction::CastSpell {
                    spell_id,
                    from_zone: Zone::Hand,
                    casting_method: CastingMethod::Normal
                } if *spell_id == spell
            )
        });
        assert!(
            !advertised_cast,
            "Charismatic Conqueror should not be castable from two tapped lands and no floating mana"
        );
    }

    #[test]
    fn mystical_tutor_resolution_prompts_for_hidden_library_choice() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);

        let alice = PlayerId::from_index(0);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner_awaiting_priority = true;

        let mystical_tutor = ironsmith_registry_test::compile_to_runtime_definition(
            "Mystical Tutor",
            "Mana Cost: {U}\nType: Instant\nSearch your library for an instant or sorcery card, reveal it, then shuffle and put that card on top.",
            false,
        )
        .expect("Mystical Tutor should compile");
        let spell = wasm
            .game
            .create_object_from_definition(&mystical_tutor, alice, Zone::Hand);
        wasm.game
            .player_mut(alice)
            .expect("Alice should exist")
            .mana_pool
            .add(ManaSymbol::Blue, 1);
        let hidden_library_ids: Vec<ObjectId> = (0..3)
            .map(|slot| {
                wasm.game.create_hidden_card_placeholder(
                    alice,
                    Zone::Library,
                    slot,
                    format!("alice-hidden-library-{slot}"),
                )
            })
            .collect();

        wasm.priority_epoch_checkpoint = Some(wasm.capture_replay_checkpoint());
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
            alice,
            compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
        ).expect("fixture has complete replacement state")));

        dispatch_priority_action_matching(&mut wasm, |action| {
            matches!(
                action,
                LegalAction::CastSpell {
                    spell_id,
                    from_zone: Zone::Hand,
                    casting_method: CastingMethod::Normal,
                } if *spell_id == spell
            )
        });
        if matches!(
            wasm.pending_decision,
            Some(DecisionContext::SelectOptions(_))
        ) {
            dispatch_select_option(&mut wasm, 0);
        }
        dispatch_pass_priority(&mut wasm);
        dispatch_pass_priority(&mut wasm);

        match wasm.pending_decision.as_ref() {
            Some(DecisionContext::SelectObjects(ctx)) => {
                assert_eq!(ctx.player, alice);
                assert_eq!(
                    ctx.candidates
                        .iter()
                        .filter(|candidate| candidate.legal)
                        .map(|candidate| candidate.id)
                        .collect::<Vec<_>>(),
                    hidden_library_ids,
                    "Mystical Tutor should prompt with hidden library candidates"
                );
            }
            other => panic!("expected Mystical Tutor search prompt, got {other:?}"),
        }
    }

    #[test]
    fn double_regeneration_shield_bolt_resolution_terminates() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.turn_number = 1;
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner = Some(ironsmith::turn_runner::TurnRunner::from_state_for_sync(
            ironsmith::turn_runner::TurnState::FirstMainPriority,
        ));
        wasm.runner_awaiting_priority = true;
        wasm.priority_state.seed_priority_tracker_for_test(0, 2);

        let skeleton_def = ironsmith_registry_test::compile_to_runtime_definition(
            "Probe Skeleton",
            "Type: Creature — Skeleton\nPower/Toughness: 1/1\n{0}: Regenerate this creature.",
            false,
        )
        .expect("Probe Skeleton should compile");
        let skeleton_id =
            wasm.game
                .create_object_from_definition(&skeleton_def, alice, Zone::Battlefield);
        let skeleton_stable = wasm
            .game
            .object(skeleton_id)
            .expect("skeleton should exist")
            .stable_id;

        let bolt_def = ironsmith_registry_test::compile_to_runtime_definition(
            "Probe Bolt",
            "Mana Cost: {0}\nType: Instant\nProbe Bolt deals 3 damage to any target.",
            false,
        )
        .expect("Probe Bolt should compile");
        let _bolt_id = wasm
            .game
            .create_object_from_definition(&bolt_def, alice, Zone::Hand);

        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
            alice,
            compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
        ).expect("fixture has complete replacement state")));

        // Put two regeneration shields on the skeleton via its {0} ability.
        for _ in 0..2 {
            dispatch_priority_action_matching(&mut wasm, |action| {
                matches!(action, LegalAction::ActivateAbility { .. })
            });
            dispatch_pass_priority(&mut wasm);
            dispatch_pass_priority(&mut wasm);
        }
        assert!(
            wasm.game.stack_is_empty(),
            "both regeneration activations should have resolved"
        );

        dispatch_priority_action_matching(&mut wasm, |action| {
            matches!(action, LegalAction::CastSpell { .. })
        });
        if matches!(wasm.pending_decision, Some(DecisionContext::Targets(_))) {
            let pending_ctx = wasm
                .pending_decision
                .take()
                .expect("expected pending target decision");
            let command = UiCommand::SelectTargets {
                targets: vec![crate::TargetInput::Object {
                    object: skeleton_id.0,
                }],
            };
            if wasm.pending_live_continuation.is_some() {
                wasm.dispatch_live_priority_continuation(pending_ctx, command)
                    .expect("target selection should dispatch");
            } else {
                wasm.dispatch_live_priority_response(pending_ctx, command)
                    .expect("target selection should dispatch");
            }
            confirm_pending_mana_payment(&mut wasm);
        }
        dispatch_pass_priority(&mut wasm);
        dispatch_pass_priority(&mut wasm);

        // Both shields can replace the destruction. Resolve the controller's
        // replacement choice before examining the committed battlefield.
        if let Some(DecisionContext::SelectOptions(options)) = &wasm.pending_decision {
            let shield = options.options.iter().find(|option| option.legal).expect("available shield");
            wasm.dispatch_routed_command(UiCommand::SelectOptions {
                option_indices: vec![shield.index],
            }, 0.0).expect("choose a regeneration shield");
        }
        assert!(wasm.game.stack_is_empty(), "pending {:?}", wasm.pending_decision);
        let survivor = wasm
            .game
            .find_object_by_stable_id(skeleton_stable)
            .expect("skeleton should still be tracked");
        let object = wasm.game.object(survivor).expect("skeleton object");
        assert_eq!(
            object.zone,
            Zone::Battlefield,
            "a regeneration shield should save the skeleton from lethal damage"
        );
        assert!(wasm.game.is_tapped(survivor), "regeneration taps");
        assert_eq!(
            wasm.game.damage_on(survivor),
            0,
            "regeneration clears damage"
        );
    }

    #[test]
    fn ward_payment_taps_untapped_lands_and_spell_resolves() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.turn_number = 1;
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner = Some(ironsmith::turn_runner::TurnRunner::from_state_for_sync(
            ironsmith::turn_runner::TurnState::FirstMainPriority,
        ));
        wasm.runner_awaiting_priority = true;
        wasm.priority_state.seed_priority_tracker_for_test(0, 2);

        let discharge = ObjectId(
            wasm.add_card_to_zone(0, "Galvanic Discharge".to_string(), "Hand".to_string(), true)
                .expect("Galvanic Discharge should load"),
        );
        let terror = ObjectId(
            wasm.add_card_to_zone(1, "Tolarian Terror".to_string(), "Battlefield".to_string(), true)
                .expect("Tolarian Terror should load"),
        );
        for _ in 0..3 {
            wasm.add_card_to_zone(0, "Mountain".to_string(), "Battlefield".to_string(), true)
                .expect("Mountain should load");
        }
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
            alice,
            compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
        ).expect("fixture has complete replacement state")));
        dispatch_priority_action_matching(&mut wasm, |action| {
            matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == discharge)
        });

        let mut saw_ward_mana_payment = false;
        for _ in 0..24 {
            let Some(ctx) = wasm.pending_decision.clone() else {
                break;
            };
            let command = match &ctx {
                DecisionContext::Priority(_) if wasm.game.stack.is_empty() => break,
                DecisionContext::Priority(_) => {
                    dispatch_pass_priority(&mut wasm);
                    continue;
                }
                DecisionContext::ManaPayment(payment) => {
                    saw_ward_mana_payment |=
                        payment.request.reason == ironsmith::costs::PaymentReason::Effect;
                    confirm_pending_mana_payment(&mut wasm);
                    continue;
                }
                DecisionContext::Targets(_) => UiCommand::SelectTargets {
                    targets: vec![TargetInput::Object { object: terror.0 }],
                },
                // Yes to paying ward and to paying energy.
                DecisionContext::Boolean(_) => UiCommand::SelectOptions {
                    option_indices: vec![1],
                },
                DecisionContext::Number(_) => UiCommand::NumberChoice { value: 3 },
                other => panic!("unexpected decision {other:?}"),
            };
            let ctx = wasm.pending_decision.take().unwrap();
            if wasm.pending_live_continuation.is_some() {
                wasm.dispatch_live_priority_continuation(ctx, command).unwrap();
            } else {
                wasm.dispatch_live_priority_response(ctx, command).unwrap();
            }
        }

        assert!(
            saw_ward_mana_payment,
            "agreeing to pay ward should offer a mana payment that can tap lands"
        );
        let tapped = wasm
            .game
            .battlefield
            .iter()
            .filter(|id| wasm.game.is_tapped(**id))
            .count();
        assert_eq!(tapped, 3, "Galvanic Discharge and ward {{2}} tap all three Mountains");
        assert_eq!(
            wasm.game.damage_on(terror),
            3,
            "the paid-for spell should resolve instead of being countered"
        );
    }

    fn cast_join_the_maestros(pay_casualty: bool) -> (WasmGame, ObjectId, bool) {
        let alice = PlayerId::from_index(0);
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.turn_number = 1;
        wasm.game.turn.phase = Phase::FirstMain;
        wasm.game.turn.step = None;
        wasm.runner = Some(ironsmith::turn_runner::TurnRunner::from_state_for_sync(
            ironsmith::turn_runner::TurnState::FirstMainPriority,
        ));
        wasm.runner_awaiting_priority = true;
        wasm.priority_state.seed_priority_tracker_for_test(0, 2);

        let spell = ObjectId(
            wasm.add_card_to_zone(0, "Join the Maestros".to_string(), "Hand".to_string(), true)
                .expect("Join the Maestros should load"),
        );
        let bears = ObjectId(
            wasm.add_card_to_zone(0, "Grizzly Bears".to_string(), "Battlefield".to_string(), true)
                .expect("Grizzly Bears should load"),
        );
        for _ in 0..5 {
            wasm.add_card_to_zone(0, "Swamp".to_string(), "Battlefield".to_string(), true)
                .expect("Swamp should load");
        }
        wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
            alice,
            compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
        ).expect("fixture has complete replacement state")));
        dispatch_priority_action_matching(&mut wasm, |action| {
            matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell)
        });

        // Answer casting prompts until the spell is on the stack.
        let mut sacrificed_while_casting = false;
        for _ in 0..12 {
            let Some(ctx) = wasm.pending_decision.clone() else {
                break;
            };
            eprintln!("cast decision: {}", format!("{ctx:?}").chars().take(300).collect::<String>());
            let command = match &ctx {
                DecisionContext::Priority(_) => break,
                DecisionContext::ManaPayment(_) => {
                    confirm_pending_mana_payment(&mut wasm);
                    continue;
                }
                DecisionContext::SelectOptions(options)
                    if options.description.starts_with("Choose optional costs") =>
                {
                    UiCommand::SelectOptions {
                        option_indices: options
                            .options
                            .iter()
                            .filter(|option| {
                                pay_casualty
                                    && option.description.to_ascii_lowercase().contains("casualty")
                            })
                            .map(|option| option.index)
                            .collect(),
                    }
                }
                DecisionContext::SelectOptions(options) => UiCommand::SelectOptions {
                    option_indices: vec![options.options[0].index],
                },
                DecisionContext::Boolean(_) => UiCommand::SelectOptions {
                    option_indices: vec![usize::from(pay_casualty)],
                },
                DecisionContext::SelectObjects(objects) => UiCommand::SelectObjects {
                    object_ids: objects
                        .candidates
                        .iter()
                        .filter(|candidate| candidate.legal)
                        .take(1)
                        .map(|candidate| candidate.id.0)
                        .collect(),
                    object_stable_ids: Vec::new(),
                    object_hidden_refs: Vec::new(),
                },
                other => panic!("unexpected casting decision {other:?}"),
            };
            let ctx = wasm.pending_decision.take().unwrap();
            if wasm.pending_live_continuation.is_some() {
                wasm.dispatch_live_priority_continuation(ctx, command).unwrap();
            } else {
                wasm.dispatch_live_priority_response(ctx, command).unwrap();
            }
        }
        if !wasm.game.battlefield.contains(&bears) {
            sacrificed_while_casting = true;
        }
        eprintln!("after cast: stack={} bears_on_bf={}", wasm.game.stack.len(), wasm.game.battlefield.contains(&bears));
        (wasm, bears, sacrificed_while_casting)
    }

    fn resolve_stack_and_count_ogres(wasm: &mut WasmGame) -> usize {
        for _ in 0..16 {
            match wasm.pending_decision.clone() {
                Some(DecisionContext::Priority(_)) if wasm.game.stack.is_empty() => break,
                Some(DecisionContext::Priority(_)) => dispatch_pass_priority(wasm),
                other => panic!("unexpected resolution decision {other:?}"),
            }
        }
        wasm.game
            .battlefield
            .iter()
            .filter(|id| {
                wasm.game
                    .object(**id)
                    .is_some_and(|object| object.name.as_str().contains("Ogre"))
            })
            .count()
    }

    #[test]
    fn casualty_sacrifices_while_casting_and_copies_the_spell() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let (mut wasm, _bears, sacrificed_while_casting) = cast_join_the_maestros(true);
        assert!(
            sacrificed_while_casting,
            "casualty's sacrifice is an additional cost paid while casting"
        );
        assert_eq!(
            wasm.game.stack.len(),
            2,
            "the spell and its casualty copy trigger should both be on the stack"
        );
        assert_eq!(resolve_stack_and_count_ogres(&mut wasm), 2);
    }

    #[test]
    fn declining_casualty_keeps_the_creature_and_adds_no_copy_trigger() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let (mut wasm, bears, _) = cast_join_the_maestros(false);
        assert!(wasm.game.battlefield.contains(&bears));
        assert_eq!(wasm.game.stack.len(), 1, "no copy trigger without the casualty cost");
        assert_eq!(resolve_stack_and_count_ogres(&mut wasm), 1);
    }

    include!("private_cost_transport_tests.rs");
    include!("payment_disclosure_undo_tests.rs");
    include!("snc_payment_disclosure_undo_tests.rs");
    include!("payment_disclosure_transaction_tests.rs");
    include!("blind_exile_play_tests.rs");
    include!("reveal_morph_payment_disclosure_tests.rs");
    include!("nonmana_unless_payment_disclosure_tests.rs");
    include!("combat_defending_actor_savepoint_tests.rs");
    include!("counter_recipient_savepoint_tests.rs");
    include!("grouped_hand_payment_disclosure_tests.rs");
    include!("verified_consult_tests.rs");

}
