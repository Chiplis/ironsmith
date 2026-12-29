use super::*;

impl GameState {
    pub(crate) fn enter_turn_timing(&mut self, phase: Phase, step: Option<Step>) {
        let new_phase = self.turn.phase != phase
            || self.turn_store.active_added_step.is_some_and(|added| added.isolated_phase);
        if step != Some(Step::Upkeep) || new_phase {
            self.clear_forecast_revealed_hand_cards();
        }
        self.turn.phase = phase;
        self.turn.step = step;
    }

    /// Record an actual upkeep boundary, including additional upkeeps.
    pub fn mark_upkeep_began(&mut self, player: PlayerId) {
        self.effect_store.continuous_effects.mark_upkeep_began(player, self.turn.turn_number);
        let controlled = self
            .battlefield
            .iter()
            .copied()
            .filter(|&id| self.current_controller(id) == Some(player))
            .collect::<Vec<_>>();
        for id in controlled {
            self.turn_store.echo_eligible_this_upkeep.remove(&id);
            if self
                .turn_store
                .came_under_control_since_last_upkeep
                .remove(&id)
                .is_some()
            {
                self.turn_store.echo_eligible_this_upkeep.insert(id);
            }
        }
        let previous = self
            .turn_store
            .current_upkeep_turn_by_player
            .insert(player, self.turn.turn_number)
            .unwrap_or(0);
        self.turn_store
            .previous_upkeep_turn_by_player
            .insert(player, previous);
    }

    pub fn finish_upkeep_duration_tracking(&mut self) {
        let players = self.turn_players();
        self.effect_store.continuous_effects.expire_at_upkeep_end(&players);
    }

    /// Whether `player` has begun an extra turn this game.
    pub fn player_has_begun_extra_turn_this_game(&self, player: PlayerId) -> bool {
        self.turn_store.players_who_began_extra_turn.contains(&player)
    }

    /// "you haven't been dealt combat damage since your last turn": combat
    /// damage dealt to `player` in any turn after their most recently
    /// completed turn (the whole game when they haven't completed one).
    pub fn player_was_dealt_combat_damage_since_their_last_turn(&self, player: PlayerId) -> bool {
        let Some(dealt_turn) = self
            .turn_store
            .player_last_dealt_combat_damage_turn
            .get(&player)
            .copied()
        else {
            return false;
        };
        self.turn_store
            .last_completed_turn_by_player
            .get(&player)
            .is_none_or(|last_turn| dealt_turn > *last_turn)
    }

    pub fn enchanted_permanent_attacked_or_blocked_since_last_upkeep(
        &self,
        aura: ObjectId,
        player: PlayerId,
    ) -> bool {
        let Some(stable_id) = self
            .object(aura)
            .and_then(|source| source.attached_to.and_then(|target| target.object_id()))
            .and_then(|attached| self.object(attached))
            .map(|attached| attached.stable_id)
        else {
            return false;
        };
        let threshold = self
            .turn_store
            .previous_upkeep_turn_by_player
            .get(&player)
            .copied()
            .unwrap_or(0);
        self.turn_store
            .creature_last_attacked_turn
            .get(&stable_id)
            .is_some_and(|turn| *turn >= threshold)
            || self
                .turn_store
                .creature_last_blocked_turn
                .get(&stable_id)
                .is_some_and(|turn| *turn >= threshold)
    }

    pub fn source_blocked_or_became_blocked_since_last_upkeep(
        &self,
        source: ObjectId,
        player: PlayerId,
    ) -> bool {
        let Some(stable_id) = self.object(source).map(|object| object.stable_id) else {
            return false;
        };
        let threshold = self
            .turn_store
            .previous_upkeep_turn_by_player
            .get(&player)
            .copied()
            .unwrap_or(0);
        self.turn_store
            .creature_last_blocked_turn
            .get(&stable_id)
            .is_some_and(|turn| *turn >= threshold)
            || self
                .turn_store
                .creature_last_became_blocked_turn
                .get(&stable_id)
                .is_some_and(|turn| *turn >= threshold)
    }

    /// Whether `player` has paid to ignore a source-wide static effect from
    /// `source` for the rest of the current turn.
    /// CR 502.2 / 731.2a-b: perform the untap step's day/night check. Both
    /// transitions look only at the previous turn's active player (or team,
    /// for shared turns), not every player.
    pub(crate) fn perform_pending_day_night_check(&mut self) {
        let Some(spells) = self.turn_store.pending_day_night_check.take() else {
            return;
        };
        if self.has_day_night() && self.is_night() {
            if spells >= 2 {
                self.set_daytime(true);
            }
        } else if self.has_day_night() && spells == 0 {
            self.set_daytime(false);
        }
    }

    pub fn player_ignores_source_static_effect_this_turn(
        &self,
        source: ObjectId,
        player: PlayerId,
    ) -> bool {
        self.turn_store
            .turn_history
            .players_ignoring_source_static_effects_this_turn
            .contains(&(source, player))
    }

    pub(crate) fn player_ignores_source_static_effect_until_end_of_turn(
        &mut self,
        source: ObjectId,
        player: PlayerId,
    ) -> bool {
        let inserted = self
            .turn_store
            .turn_history
            .players_ignoring_source_static_effects_this_turn
            .insert((source, player))
            .is_none();
        if inserted {
            self.mark_continuous_state_dirty();
            self.bump_mutation_revision();
        }
        inserted
    }

    /// Whether `player` has taken the special action that lets them ignore the
    /// attached-object rule restrictions from `source` this turn.
    pub fn player_ignores_attached_static_restrictions_this_turn(
        &self,
        source: ObjectId,
        player: PlayerId,
    ) -> bool {
        self.turn_store
            .turn_history
            .players_ignoring_attached_static_restrictions_this_turn
            .contains(&(source, player))
    }

    /// Whether the current controller of the source's attached object has paid
    /// to ignore the source's rule restrictions this turn.
    pub fn attached_static_restrictions_are_ignored_this_turn(&self, source: ObjectId) -> bool {
        let Some(crate::object::AttachmentTarget::Object(attached_id)) =
            self.object(source).and_then(|object| object.attached_to)
        else {
            return false;
        };
        self.controller_of_id(attached_id).is_some_and(|player| {
            self.player_ignores_attached_static_restrictions_this_turn(source, player)
        })
    }

    /// Suppress the source's rule-restriction abilities through the current
    /// turn boundary without disabling unrelated abilities of that source.
    pub(crate) fn player_ignores_attached_static_restrictions_until_end_of_turn(
        &mut self,
        source: ObjectId,
        player: PlayerId,
    ) -> bool {
        let inserted = self
            .turn_store
            .turn_history
            .players_ignoring_attached_static_restrictions_this_turn
            .insert((source, player))
            .is_none();
        if inserted {
            self.mark_continuous_state_dirty();
            self.bump_mutation_revision();
        }
        inserted
    }

    /// Add one step directly before the next occurrence of `before` this turn.
    pub fn add_step_before(&mut self, step: Step, before: Step) {
        self.add_step_at(step, AddedStepPlacement::BeforeStep(before));
    }

    /// Add one step directly after the next occurrence of `after` this turn.
    pub fn add_step_after(&mut self, step: Step, after: Step) {
        self.add_step_at(step, AddedStepPlacement::AfterStep(after));
    }

    /// Apply a CR 500.10a “you get” addition before a named step.
    pub fn add_step_before_for_controller(
        &mut self,
        controller: PlayerId,
        step: Step,
        before: Step,
    ) -> bool {
        self.add_step_for_controller_at(controller, step, AddedStepPlacement::BeforeStep(before))
    }

    /// Apply a CR 500.10a “you get” addition after a named step.
    pub fn add_step_after_for_controller(
        &mut self,
        controller: PlayerId,
        step: Step,
        after: Step,
    ) -> bool {
        self.add_step_for_controller_at(controller, step, AddedStepPlacement::AfterStep(after))
    }

    /// Add a phase containing only `step` directly after `after` this turn.
    pub fn add_step_after_phase(&mut self, step: Step, after: Phase) {
        self.add_step_at(step, AddedStepPlacement::AfterPhase(after));
    }

    /// Apply a CR 500.10a “you get” step addition.
    ///
    /// Such an addition does nothing during a turn other than the effect
    /// controller's turn.
    pub fn add_step_after_phase_for_controller(
        &mut self,
        controller: PlayerId,
        step: Step,
        after: Phase,
    ) -> bool {
        self.add_step_for_controller_at(controller, step, AddedStepPlacement::AfterPhase(after))
    }

    fn add_step_for_controller_at(
        &mut self,
        controller: PlayerId,
        step: Step,
        placement: AddedStepPlacement,
    ) -> bool {
        if !self.is_active_player(controller) {
            return false;
        }
        self.add_step_at(step, placement);
        true
    }

    fn add_step_at(&mut self, step: Step, placement: AddedStepPlacement) {
        self.normalize_additional_phase_metadata();
        let creation_order = self.turn_store.next_turn_schedule_order;
        self.turn_store.next_turn_schedule_order = creation_order.saturating_add(1);
        self.turn_store.added_steps.push(AddedStep {
            step,
            placement,
            turn_number: self.turn.turn_number,
            creation_order,
        });
    }

    /// Schedule one independently consumable skip of `player`'s next `step`.
    pub fn skip_next_step(&mut self, player: PlayerId, step: Step) {
        let player = self.team_turn_representative(player);
        let tally = self
            .turn_store
            .skipped_steps
            .entry((player, step))
            .or_default();
        *tally = tally.saturating_add(1);
    }

    pub fn pending_step_skips(&self, player: PlayerId, step: Step) -> u32 {
        let player = self.team_turn_representative(player);
        self.turn_store
            .skipped_steps
            .get(&(player, step))
            .copied()
            .unwrap_or(0)
    }

    /// Consume exactly one applicable step skip.
    pub fn consume_step_skip(&mut self, player: PlayerId, step: Step) -> bool {
        let player = self.team_turn_representative(player);
        let key = (player, step);
        let Some(remaining) = self.turn_store.skipped_steps.get_mut(&key) else {
            return false;
        };
        *remaining = remaining.saturating_sub(1);
        if *remaining == 0 {
            self.turn_store.skipped_steps.remove(&key);
        }
        true
    }

    /// Remove and return additions at one boundary, newest-created first.
    pub(crate) fn take_added_steps(&mut self, placement: AddedStepPlacement) -> Vec<ScheduledStep> {
        let phase = match placement {
            AddedStepPlacement::BeforeStep(anchor) | AddedStepPlacement::AfterStep(anchor) =>
                self.turn_store.active_added_step.filter(|current| current.step == anchor)
                    .map_or(anchor.containing_phase(), |current| current.phase),
            AddedStepPlacement::AfterPhase(phase) => phase,
        };
        self.take_added_steps_in_phase(placement, phase)
    }

    pub(crate) fn take_added_steps_in_phase(
        &mut self, placement: AddedStepPlacement, phase: Phase,
    ) -> Vec<ScheduledStep> {
        self.take_added_step_records(placement)
            .into_iter()
            .map(|addition| ScheduledStep {
                phase: if matches!(placement, AddedStepPlacement::AfterPhase(_)) {
                    addition.step.containing_phase()
                } else {
                    phase
                },
                step: addition.step,
                isolated_phase: matches!(placement, AddedStepPlacement::AfterPhase(_)),
            })
            .collect()
    }

    fn take_added_step_records(&mut self, placement: AddedStepPlacement) -> Vec<AddedStep> {
        let turn_number = self.turn.turn_number;
        let mut selected = Vec::new();
        for index in (0..self.turn_store.added_steps.len()).rev() {
            let addition = self.turn_store.added_steps[index];
            if addition.turn_number == turn_number && addition.placement == placement {
                self.turn_store.added_steps.remove(index);
                selected.push(addition);
            }
        }
        selected
    }

    /// Add an I019 phase group to the shared creation-ordered phase schedule.
    ///
    /// All phases in one effect share a creation sequence so their written
    /// order remains stable, while later-created groups run first.
    pub(crate) fn add_additional_phase_group(
        &mut self,
        phases: impl IntoIterator<Item = Phase>,
    ) -> Option<u64> {
        let phases = phases.into_iter().collect::<Vec<_>>();
        if phases.is_empty() {
            return None;
        }
        self.normalize_additional_phase_metadata();
        let creation_order = self.turn_store.next_turn_schedule_order;
        self.turn_store.next_turn_schedule_order = creation_order.saturating_add(1);
        let count = phases.len();
        self.turn_store.additional_phases.splice(0..0, phases);
        self.turn_store
            .additional_phase_orders
            .splice(0..0, std::iter::repeat_n(creation_order, count));
        self.turn_store
            .additional_phase_only_steps
            .splice(0..0, std::iter::repeat_n(None, count));
        Some(creation_order)
    }

    /// Merge CR 500.10 single-step phases into the same schedule used by
    /// additional full phases, ordered by their shared creation sequence.
    pub(crate) fn queue_added_step_phases_after(&mut self, phase: Phase) {
        let additions = self.take_added_step_records(AddedStepPlacement::AfterPhase(phase));
        if additions.is_empty() {
            return;
        }
        self.normalize_additional_phase_metadata();
        for addition in additions {
            self.turn_store
                .additional_phases
                .push(addition.step.containing_phase());
            self.turn_store
                .additional_phase_orders
                .push(addition.creation_order);
            self.turn_store
                .additional_phase_only_steps
                .push(Some(addition.step));
        }

        let store: &mut TurnStateRecords = &mut self.turn_store;
        let mut entries = store
            .additional_phases
            .drain(..)
            .zip(store.additional_phase_orders.drain(..))
            .zip(store.additional_phase_only_steps.drain(..))
            .map(|((phase, order), only_step)| (phase, order, only_step))
            .collect::<Vec<_>>();
        entries.sort_by(|left, right| right.1.cmp(&left.1));
        for (phase, order, only_step) in entries {
            self.turn_store.additional_phases.push(phase);
            self.turn_store.additional_phase_orders.push(order);
            self.turn_store.additional_phase_only_steps.push(only_step);
        }
    }

    /// Pop the next full or CR 500.10 synthetic phase.
    pub(crate) fn pop_additional_phase(&mut self) -> Option<(Phase, Option<Step>)> {
        self.normalize_additional_phase_metadata();
        self.turn_store.added_combat_order = None;
        if self.turn_store.additional_phases.is_empty() {
            return None;
        }
        let phase = self.turn_store.additional_phases.remove(0);
        let order = self.turn_store.additional_phase_orders.remove(0);
        let only_step = self.turn_store.additional_phase_only_steps.remove(0);
        if phase == Phase::Combat {
            if only_step.is_none() {
                self.turn_store.added_combat_order = Some(order);
            }
            let mut activated = false;
            for restriction in &mut self.effect_store.restriction_effects {
                if restriction.starts_in_added_combat == Some(order) {
                    restriction.starts_in_added_combat = None;
                    activated = true;
                }
            }
            if activated {
                self.update_cant_effects();
            }
        }
        Some((phase, only_step))
    }

    /// Backfill metadata for legacy callers that still populate the public
    /// phase vector directly. Such entries are treated as one creation group.
    fn normalize_additional_phase_metadata(&mut self) {
        let phase_count = self.turn_store.additional_phases.len();
        self.turn_store
            .additional_phase_orders
            .truncate(phase_count);
        self.turn_store
            .additional_phase_only_steps
            .truncate(phase_count);

        let missing_orders =
            phase_count.saturating_sub(self.turn_store.additional_phase_orders.len());
        if missing_orders > 0 {
            let creation_order = self.turn_store.next_turn_schedule_order;
            self.turn_store.next_turn_schedule_order = creation_order.saturating_add(1);
            self.turn_store
                .additional_phase_orders
                .extend(std::iter::repeat_n(creation_order, missing_orders));
        }
        self.turn_store
            .additional_phase_only_steps
            .resize(phase_count, None);
    }

    /// Whether a multiplayer profile already picked the seat that takes the
    /// first turn while it randomized seating.
    ///
    /// Free-for-All, Grand Melee, and the team variants choose their starting
    /// seat as part of `enable_*`, so the generic CR 103.2 draw must not run a
    /// second time and re-roll their decision.
    pub fn starting_player_is_profile_chosen(&self) -> bool {
        self.free_for_all.is_some()
            || self.grand_melee.is_some()
            || self.team_vs_team.is_some()
            || self.emperor.is_some()
            || self.two_headed_giant.is_some()
            || self.alternating_teams.is_some()
    }

    /// Pick the player who takes the first turn at random (CR 103.2), keeping
    /// the seating arrangement intact.
    ///
    /// Only the rotation of `turn_order` changes, so who sits to a player's
    /// left is still what the lobby seated; the chosen seat simply becomes the
    /// head of the order, which is also what `should_skip_first_turn_draw`
    /// reads for the play/draw rule. Randomness comes from the match RNG, so
    /// every peer replaying the same seeded setup picks the same seat.
    pub fn randomize_starting_player(&mut self) -> Option<PlayerId> {
        let len = self.turn_store.turn_order.len();
        if len == 0 {
            return None;
        }
        // CR 103.1c: a face-up conspiracy saying "You are the starting
        // player" (Power Play) replaces the random determination; if several
        // players would be the starting player, one of them is chosen at random.
        let mut forced: Vec<PlayerId> = Vec::new();
        for id in self.zone_ids(Zone::Command).collect::<Vec<_>>() {
            let Some(object) = self.object(id) else {
                continue;
            };
            if self.is_face_down(id) {
                continue;
            }
            let has_power_play = object.abilities_slice().iter().any(|ability| {
                matches!(&ability.kind, crate::ability::AbilityKind::Static(static_ability)
                    if matches!(static_ability.id(),
                        crate::static_abilities::StaticAbilityId::YouAreTheStartingPlayer
                            | crate::static_abilities::StaticAbilityId::StartingPlayer))
            });
            if has_power_play
                && self.turn_store.turn_order.contains(&object.owner)
                && !forced.contains(&object.owner)
            {
                forced.push(object.owner);
            }
        }
        let starting_player = if forced.is_empty() {
            let mut positions = (0..len).collect::<Vec<_>>();
            self.shuffle_slice(&mut positions);
            self.turn_store.turn_order[positions[0]]
        } else if forced.len() == 1 {
            forced[0]
        } else {
            let mut positions = (0..forced.len()).collect::<Vec<_>>();
            self.shuffle_slice(&mut positions);
            forced[positions[0]]
        };
        self.set_starting_player(starting_player);
        Some(starting_player)
    }

    /// Rotate the seating order onto an already-chosen starting seat without
    /// consuming randomness, for checkpoint and restart boundaries.
    pub fn set_starting_player(&mut self, starting_player: PlayerId) {
        let Some(start) = self
            .turn_store
            .turn_order
            .iter()
            .position(|player| *player == starting_player)
        else {
            return;
        };
        self.turn_store.turn_order.rotate_left(start);
        self.turn.active_player = starting_player;
        self.turn.priority_player = Some(starting_player);
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
    }

    /// Return the next player in turn order who is still in the game.
    ///
    /// This is the common CR 800.4 routing primitive for priority and rule
    /// choices after a multiplayer participant leaves.
    pub fn next_player_in_game_after(&self, player: PlayerId) -> Option<PlayerId> {
        let len = self.turn_store.turn_order.len();
        if len == 0 {
            return None;
        }
        let current_index = self
            .turn_store
            .turn_order
            .iter()
            .position(|candidate| *candidate == player)
            .unwrap_or(0);
        (1..=len)
            .map(|offset| self.turn_store.turn_order[(current_index + offset) % len])
            .find(|candidate| {
                self.player(*candidate)
                    .is_some_and(|candidate| candidate.is_in_game())
            })
    }

    /// Player who receives priority when a new priority window opens.
    ///
    /// Normally this is the active player. If that player left during their
    /// turn, the turn continues but priority starts with the next player still
    /// in the game (CR 800.4a, 800.4j).
    pub fn priority_recipient_for_new_window(&self) -> Option<PlayerId> {
        if self.grand_melee.is_some() {
            let eligible = self.priority_players_for_current_turn();
            if eligible.contains(&self.turn.active_player) {
                return Some(self.turn.active_player);
            }
            return self
                .turn_store
                .turn_order
                .iter()
                .position(|player| *player == self.turn.active_player)
                .and_then(|index| {
                    (1..=self.turn_store.turn_order.len())
                        .map(|offset| {
                            self.turn_store.turn_order
                                [(index + offset) % self.turn_store.turn_order.len()]
                        })
                        .find(|player| eligible.contains(player))
                });
        }
        if let Some(active_team) = self.active_team_index() {
            return self
                .primary_player_for_team(active_team)
                .or_else(|| self.next_team_turn_representative_after(self.turn.active_player));
        }
        self.player(self.turn.active_player)
            .filter(|player| player.is_in_game())
            .map(|player| player.id)
            .or_else(|| self.next_player_in_game_after(self.turn.active_player))
    }

    pub fn reset_priority_for_new_window(&mut self) {
        self.turn.priority_player = self.priority_recipient_for_new_window();
    }

    /// Current player information while the player remains in the game, or a
    /// frozen pre-departure snapshot afterward (CR 800.4i).
    pub fn player_last_known_information(&self, player: PlayerId) -> Option<&Player> {
        let current = self.players.get(player.index())?;
        if current.has_left_game {
            self.turn_store
                .departed_player_history
                .get(&player)
                .map(|history| &history.player_lki)
                .or(Some(current))
        } else {
            Some(current)
        }
    }

    /// Full-game committed action/event records involving `player`.
    ///
    /// Unlike turn-scoped history, this remains queryable after the player
    /// leaves and does not expire at their would-be next-turn boundary.
    pub fn action_history_for_player(
        &self,
        player: PlayerId,
    ) -> impl Iterator<Item = &TurnEventRecord> {
        self.turn_store
            .action_history
            .iter()
            .filter(move |record| record.involves_player(player))
    }

    /// Actions from a player's most recent turn.
    ///
    /// For departed players this remains available only until their next turn
    /// after leaving would have begun, as required by CR 800.4i.
    /// Record once per completed player operation, never once per recipient.
    pub fn record_player_named_action(&mut self, player: PlayerId, label: &str) -> Result<(), crate::effects::ExecutionError> {
        self.record_player_named_actions(std::iter::once((player, label)))
    }
    /// Validate the entire completion batch before changing any history.
    pub fn record_player_named_actions<'a>(&mut self, actions: impl IntoIterator<Item=(PlayerId, &'a str)>) -> Result<(), crate::effects::ExecutionError> {
        let mut turn_updates = std::collections::HashMap::new();
        let mut combat_updates = std::collections::HashMap::new();
        let history = &self.turn_store.turn_history;
        for (player, label) in actions {
            let label = label.trim().to_ascii_lowercase();
            if label.is_empty() { continue; }
            let key = (player, label.clone());
            let combat_key = (self.turn_store.combat_phases_started_this_turn, player, label);
            let total = turn_updates.get(&key).copied().or_else(||history.player_named_actions.get(&key).copied()).unwrap_or(0u32).saturating_add(1);
            if matches!(self.turn.phase, crate::game_state::Phase::Combat) {
                let combat_total = combat_updates.get(&combat_key).copied().or_else(||history.player_named_actions_by_combat.get(&combat_key).copied()).unwrap_or(0u32).saturating_add(1);
                combat_updates.insert(combat_key, combat_total);
            }
            turn_updates.insert(key, total);
        }
        if !turn_updates.is_empty() {
            self.turn_store.turn_history.player_named_actions.extend(turn_updates);
            self.turn_store.turn_history.player_named_actions_by_combat.extend(combat_updates);
            self.mark_continuous_state_dirty();
        }
        Ok(())
    }
    /// Amount predicates read the existing authoritative completion journal,
    /// not a source's incarnation counter or an event-shaped announcement.
    pub fn player_named_action_count_with_minimum_amount(&self, player: PlayerId, label: &str, window: ironsmith_core::value_model::PlayerActionWindow, minimum_amount: u32) -> Result<u32, crate::effects::ExecutionError> {
        use ironsmith_core::value_model::PlayerActionWindow;
        if matches!(window, PlayerActionWindow::ThisCombat) && !matches!(self.turn.phase, crate::game_state::Phase::Combat) { return Ok(0); }
        let history = match window {
            PlayerActionWindow::ThisTurn | PlayerActionWindow::ThisCombat => Some(&self.turn_store.turn_history),
            PlayerActionWindow::LastOwnTurn => self.last_turn_history_for_player(player),
        };
        let Some(history) = history else { return Ok(0); };
        let mut count = 0u32;
        for record in history.projected_records() {
            if record.event.completed_action_provenance().is_none() { continue; }
            let Some(action) = record.event.downcast::<crate::events::NamedActionEvent>() else { continue; };
            if action.player != player || !action.label.eq_ignore_ascii_case(label.trim()) || action.amount < minimum_amount { continue; }
            if matches!(window, PlayerActionWindow::ThisCombat) {
                // Authoritative producers stamp None for a noncombat operation.
                if action.combat_phase != Some(self.turn_store.combat_phases_started_this_turn) { continue; }
            }
            count = count.saturating_add(1);
        }
        Ok(count)
    }
    pub fn player_named_action_count(&self, player: PlayerId, label: &str, window: ironsmith_core::value_model::PlayerActionWindow) -> u32 {
        use ironsmith_core::value_model::PlayerActionWindow;
        let key = (player, label.trim().to_ascii_lowercase());
        match window {
            PlayerActionWindow::ThisTurn => self.turn_store.turn_history.player_named_actions.get(&key).copied().unwrap_or(0),
            PlayerActionWindow::ThisCombat => if matches!(self.turn.phase, crate::game_state::Phase::Combat) {
                self.turn_store.turn_history.player_named_actions_by_combat.get(&(self.turn_store.combat_phases_started_this_turn, key.0, key.1)).copied().unwrap_or(0)
            } else { 0 },
            PlayerActionWindow::LastOwnTurn => self.last_turn_history_for_player(player).and_then(|history| history.player_named_actions.get(&key)).copied().unwrap_or(0),
        }
    }

    pub fn last_turn_history_for_player(&self, player: PlayerId) -> Option<&TurnHistory> {
        if self
            .players
            .get(player.index())
            .is_some_and(|current| current.has_left_game)
        {
            return self
                .turn_store
                .departed_player_history
                .get(&player)
                .filter(|history| self.turn.turn_number < history.last_turn_expires_before_turn)
                .and_then(|history| history.last_turn_history.as_ref());
        }
        self.turn_store.last_turn_history_by_player.get(&player)
    }

    /// Turn number at which `player`'s next non-skipped turn would begin if
    /// they remained in the game. This snapshots the shared CR 800.4i/800.4m
    /// boundary before the leave-game procedure removes their future turns.
    pub(crate) fn next_turn_number_if_player_stayed(&self, player: PlayerId) -> u32 {
        if self.turn_store.turn_order.is_empty() {
            return self.turn.turn_number;
        }

        if let Some(shared) = self.shared_team_turns()
            && let Some(target_team) = self.team_index_for(player)
            && let Some(anchor_team) = self
                .team_index_for(self.normal_turn_order_anchor())
                .or_else(|| self.active_team_index())
        {
            let mut simulated_turn_number = self.turn.turn_number;
            let mut simulated_extra_turns = self.turn_store.extra_turns.clone();
            let mut simulated_skip_next_turn = self.turn_store.skip_next_turn.clone();
            let max_iterations = shared
                .team_order()
                .len()
                .saturating_mul(16)
                .saturating_add(simulated_extra_turns.len().saturating_mul(2))
                .saturating_add(16)
                .max(1);

            // CR 500.7: extra turns don't move the normal rotation.
            let mut normal_anchor = anchor_team;
            for _ in 0..max_iterations {
                let candidate_team = loop {
                    let candidate = if let Some(extra_turn) = simulated_extra_turns.pop() {
                        let Some(team) = self.team_index_for(extra_turn) else {
                            continue;
                        };
                        team
                    } else {
                        let current_index = shared
                            .team_order()
                            .iter()
                            .position(|team| *team == normal_anchor)
                            .unwrap_or(0);
                        let team =
                            shared.team_order()[(current_index + 1) % shared.team_order().len()];
                        normal_anchor = team;
                        team
                    };

                    let skipped = simulated_skip_next_turn
                        .iter()
                        .copied()
                        .find(|player| self.team_index_for(*player) == Some(candidate));
                    if let Some(skipped) = skipped {
                        simulated_skip_next_turn.remove(&skipped);
                        continue;
                    }
                    break candidate;
                };

                simulated_turn_number = simulated_turn_number.saturating_add(1);
                if candidate_team == target_team {
                    return simulated_turn_number;
                }
            }

            return self.turn.turn_number.saturating_add(1);
        }

        // The loss event marks the hypothetical player before removing them
        // from the turn order. Include their turn for CR 800.4i and 800.4m.
        let takes_turn_if_player_stayed = |candidate| {
            self.player(candidate).is_some_and(|candidate| {
                candidate.is_in_game()
                    || (candidate.id == player && candidate.has_lost && !candidate.has_left_game)
            })
        };
        if !self
            .turn_store
            .turn_order
            .iter()
            .copied()
            .any(takes_turn_if_player_stayed)
        {
            return self.turn.turn_number.saturating_add(1);
        }

        // CR 500.7: extra turns don't move the normal rotation.
        let mut simulated_anchor = self.normal_turn_order_anchor();
        let mut simulated_turn_number = self.turn.turn_number;
        let mut simulated_extra_turns = self.turn_store.extra_turns.clone();
        let mut simulated_skip_next_turn = self.turn_store.skip_next_turn.clone();
        let max_iterations = self
            .turn_store
            .turn_order
            .len()
            .saturating_mul(16)
            .saturating_add(simulated_extra_turns.len().saturating_mul(2))
            .saturating_add(16)
            .max(1);

        for _ in 0..max_iterations {
            let current_index = self
                .turn_store
                .turn_order
                .iter()
                .position(|candidate| *candidate == simulated_anchor)
                .unwrap_or(0);
            let mut normal_index = (current_index + 1) % self.turn_store.turn_order.len();
            let next_player = loop {
                let (candidate, is_extra_turn) =
                    if let Some(extra_turn) = simulated_extra_turns.pop() {
                        (extra_turn, true)
                    } else {
                        let candidate = self.turn_store.turn_order[normal_index];
                        normal_index = (normal_index + 1) % self.turn_store.turn_order.len();
                        (candidate, false)
                    };
                if !takes_turn_if_player_stayed(candidate) {
                    continue;
                }
                if simulated_skip_next_turn.remove(&candidate) {
                    continue;
                }
                if !is_extra_turn {
                    simulated_anchor = candidate;
                }
                break candidate;
            };

            simulated_turn_number = simulated_turn_number.saturating_add(1);
            if next_player == player {
                return simulated_turn_number;
            }
        }

        self.turn.turn_number.saturating_add(1)
    }

    /// Retain the actual departure state for independent pending abilities.
    /// Only the same incarnation and expected zone may refresh an old receipt.
    pub(crate) fn refresh_pending_ability_source_lki(
        &mut self,
        snapshot: &crate::snapshot::ObjectSnapshot,
    ) {
        self.for_each_stack_mut(|stack| {
            for entry in stack {
                if entry.is_ability
                    && (entry.object_id == snapshot.object_id
                        || entry
                            .source_snapshot
                            .as_ref()
                            .is_some_and(|source| source.object_id == snapshot.object_id))
                    && entry
                        .source_snapshot
                        .as_ref()
                        .is_none_or(|source| source.zone == snapshot.zone)
                {
                    entry.source_stable_id = Some(snapshot.stable_id);
                    entry
                        .source_name
                        .get_or_insert_with(|| snapshot.name.clone());
                    entry.source_snapshot = Some(snapshot.clone());
                }
            }
        });
        for entry in &mut self.effect_store.pending_trigger_entries {
            if (entry.source == snapshot.object_id
                || entry
                    .source_snapshot
                    .as_ref()
                    .is_some_and(|source| source.object_id == snapshot.object_id))
                && entry
                    .source_snapshot
                    .as_ref()
                    .is_none_or(|source| source.zone == snapshot.zone)
            {
                entry.source_snapshot = Some(snapshot.clone());
            }
        }
    }

    /// Perform the immediate multiplayer leave-game procedure (CR 800.4).
    ///
    /// Owned objects cease to exist without a zone change, control effects end,
    /// noncard stack objects cease to exist, and remaining objects controlled by
    /// the departing player are exiled. Runtime effects, queued choices, combat
    /// state, and future turns that can no longer involve that player are also
    /// pruned in the same atomic procedure.
    pub fn leave_game(&mut self, player: PlayerId) -> Result<bool, crate::effects::ExecutionError> {
        self.leave_game_group(&[player])
            .map(|left| left.contains(&player))
    }
    pub(crate) fn leave_game_group(
        &mut self,
        players: &[PlayerId],
    ) -> Result<Vec<PlayerId>, crate::effects::ExecutionError> {
        if players.is_empty() {
            return Ok(Vec::new());
        }
        let checkpoint = self.clone();
        let result = (|| {
            let was_in_progress =
                std::mem::replace(&mut self.turn_store.leave_game_in_progress, true);
            self.refresh_continuous_state()
                .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
            let previous_monarch = self.monarch();
            // Departure can advance a lane or its active team representative.
            // CR 725.4 uses the original turn's anchor, not that later mutation.
            let active_player = self.turn.active_player;
            let turn_order = self.turn_store.turn_order.clone();
            let pinned_lookback =
                crate::effects::helpers::begin_simultaneous_zone_change_lookback(self);
            let opened_batch = self.open_simultaneous_action();
            let mut left = Vec::new();
            for player in players {
                if self.leave_game_procedure(*player)? {
                    left.push(*player);
                }
            }
            if previous_monarch.is_some_and(|holder| left.contains(&holder)) {
                // Every original departure must finish before eligibility is
                // queried: another departing player's static restriction may
                // have prevented the eventual successor in an intermediate frame.
                self.set_monarch_designation_unpublished(None);
                self.refresh_continuous_state()
                    .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
                let eligible = |candidate: PlayerId| {
                    self.player(candidate)
                        .is_some_and(|player| player.is_in_game())
                        && self.can_become_monarch(candidate)
                };
                let successor = if eligible(active_player) {
                    Some(active_player)
                } else {
                    let len = turn_order.len();
                    let start = turn_order
                        .iter()
                        .position(|candidate| *candidate == active_player)
                        .or_else(|| {
                            previous_monarch.and_then(|holder| {
                                turn_order.iter().position(|candidate| *candidate == holder)
                            })
                        })
                        .unwrap_or(0);
                    (1..=len)
                        .map(|offset| turn_order[(start + offset) % len])
                        .find(|candidate| eligible(*candidate))
                };
                self.set_monarch_designation_unpublished(successor);
            }
            self.turn_store.leave_game_in_progress = was_in_progress;
            self.close_simultaneous_action(opened_batch);
            crate::effects::helpers::end_simultaneous_zone_change_lookback(self, pinned_lookback);
            self.publish_monarch_change(previous_monarch)?;
            self.synchronize_focused_grand_melee_lane();
            Ok(left)
        })();
        if result.is_err() {
            self.restore_execution_checkpoint(checkpoint, false);
        }
        result
    }

    fn leave_game_procedure(
        &mut self,
        player: PlayerId,
    ) -> Result<bool, crate::effects::ExecutionError> {
        if self
            .player(player)
            .is_none_or(|candidate| candidate.has_left_game)
        {
            return Ok(false);
        }

        let departing_turn_boundary = self.next_turn_number_if_player_stayed(player);
        self.record_phased_out_under_departed(player, departing_turn_boundary);
        self.reveal_face_down_objects(Some(player));
        let departing_team = self.team_index_for(player);
        let was_active_player = self.is_active_player(player);
        let had_priority = self.turn.priority_player == Some(player);
        let priority_team = had_priority.then(|| self.priority_team_index()).flatten();
        let Some(mut player_lki) = self.players.get(player.index()).cloned() else {
            return Ok(false);
        };
        player_lki.has_left_game = true;
        let last_turn_history = if was_active_player {
            Some(self.turn_store.turn_history.clone())
        } else {
            self.turn_store
                .last_turn_history_by_player
                .get(&player)
                .cloned()
        };
        self.turn_store.departed_player_history.insert(
            player,
            DepartedPlayerHistory {
                player_lki,
                last_turn_history,
                last_turn_expires_before_turn: departing_turn_boundary,
            },
        );
        if let Some(candidate) = self.player_mut(player) {
            candidate.has_left_game = true;
        }
        self.handle_grand_melee_player_departure(player);
        if was_active_player
            && let Some(team) = departing_team
            && let Some(primary) = self.primary_player_for_team(team)
        {
            self.turn.active_player = primary;
        }

        // Planechase transfers the planar controller, communal ownership, and
        // control of planar-card abilities before CR 800.4a removes objects.
        self.prepare_planechase_player_departure(player);
        let departed_planar_faces = self.departing_face_up_planar_snapshots(player);

        // Hidden cards the player must still disclose at the end of the match
        // (hand, face-down spells and permanents) are snapshotted first.
        self.note_departing_hidden_cards(player);
        // CR 800.4a first removes every object the player owns. This is not a
        // zone change, so remove_object deliberately emits no zone-change event.
        let owned_objects = self
            .objects_map()
            .values()
            // CR 800.4n is an explicit exception to CR 800.4a: ante cards
            // remain in the game when their owner leaves a multiplayer game.
            .filter(|object| object.owner == player && object.zone != Zone::Ante)
            .map(|object| (object.id, object.stable_id))
            .collect::<Vec<_>>();
        let removed_ids = owned_objects
            .iter()
            .map(|(id, _)| *id)
            .collect::<HashSet<_>>();
        let removed_stable_ids = owned_objects
            .iter()
            .map(|(_, stable_id)| *stable_id)
            .collect::<HashSet<_>>();
        // Scheme state needs owner information that CR 800.4a removes below.
        self.handle_archenemy_player_departure(player);
        // CR 702.106e reveals hidden agendas before their owner's objects leave.
        self.handle_conspiracy_player_departure(player);
        // CR 603.6c: leaves-the-battlefield abilities also trigger when a
        // phased-in permanent leaves the game because its owner leaves the
        // game. Capture the permanents' last known information (and the
        // look-back trigger sources, CR 603.10a) before they are removed.
        let mut departing_permanents = owned_objects
            .iter()
            .filter(|(object_id, _)| {
                self.battlefield.contains(object_id) && !self.is_phased_out(*object_id)
            })
            .filter_map(|(object_id, _)| {
                self.object(*object_id).map(|object| {
                    (
                        *object_id,
                        self.cached_object_snapshot_with_calculated_characteristics(object),
                    )
                })
            })
            .collect::<Vec<_>>();
        departing_permanents.sort_by_key(|(object_id, _)| object_id.0);
        let departing_lookback = if departing_permanents.is_empty() {
            Vec::new()
        } else {
            self.trigger_source_lookback_snapshots()
        };
        // CR 800.4a also removes phased-out permanents and other owned objects
        // without a zone change. Their independently controlled pending
        // abilities still need exact source LKI after this history expires.
        let departing_source_snapshots = owned_objects
            .iter()
            .filter_map(|(id, _)| {
                self.object(*id).map(|object| {
                    self.cached_object_snapshot_with_calculated_characteristics(object)
                })
            })
            .collect::<Vec<_>>();
        for snapshot in &departing_source_snapshots {
            self.refresh_pending_ability_source_lki(snapshot);
        }
        for (object_id, _) in &owned_objects {
            self.remove_object(*object_id);
        }
        let departure_batch = if departing_permanents.is_empty() {
            None
        } else {
            Some(self.simultaneous_action_batch().unwrap_or_else(|| {
                self.provenance_graph_mut()
                    .alloc_root_event(crate::events::EventKind::ObjectLeavesGame)
            }))
        };
        for (object_id, snapshot) in departing_permanents {
            let event = crate::events::zones::ObjectLeavesGameEvent::new(
                object_id,
                snapshot,
                crate::events::cause::EventCause::from_game_rule(),
            );
            let provenance = self
                .provenance_graph_mut()
                .alloc_root_event(crate::events::EventKind::ObjectLeavesGame);
            self.queue_trigger_event(
                provenance,
                crate::triggers::TriggerEvent::new_with_provenance(event, provenance)
                    .with_simultaneous_batch(
                        departure_batch.expect("departing permanent has a batch"),
                    )
                    .with_lookback_source_snapshots(departing_lookback.clone()),
            );
        }
        self.handle_planechase_player_departure(player, &removed_ids, departed_planar_faces);
        self.handle_vanguard_player_departure(player);
        self.handle_attraction_player_departure(player);

        // End every effect that gives the departing player control. Other
        // resolved continuous effects survive until their ordinary duration;
        // turn-relative ones expire when this player's next turn would have
        // begun (CR 800.4m).
        self.effect_store
            .continuous_effects
            .prepare_for_departing_player(player, departing_turn_boundary.saturating_sub(1));
        self.effect_store
            .grant_registry
            .prepare_for_departing_player(player, departing_turn_boundary.saturating_sub(1));
        self.effect_store
            .replacement_effects
            .prepare_for_departing_player(player, departing_turn_boundary);
        self.effect_store
            .prevention_effects
            .prepare_for_departing_player(player, departing_turn_boundary);
        self.effect_store
            .delayed_triggers
            .retain(|trigger| trigger.controller != player);
        self.effect_store
            .pending_trigger_entries
            .retain(|trigger| trigger.controller != player);
        self.effect_store
            .active_state_trigger_conditions
            .retain(|key| !removed_stable_ids.contains(&key.source_stable_id));
        self.effect_store
            .granted_mana_abilities
            .retain(|ability| ability.controller != player);
        self.effect_store
            .temporary_spell_cost_reductions
            .retain(|effect| effect.player != player);
        for effect in self
            .effect_store
            .temporary_spell_cost_reductions
            .iter_mut()
            .filter(|effect| {
                effect.duration_controller == player
                    && matches!(
                        effect.duration,
                        Until::YourNextTurn
                            | Until::YourNextTurnEnd
                            | Until::YourNextUpkeep
                            | Until::ControllersNextUntapStep
                    )
            })
        {
            effect.duration = Until::YourNextTurnEnd;
            effect.expires_end_of_turn = departing_turn_boundary.saturating_sub(1);
        }
        self.effect_store
            .temporary_spell_ability_grants
            .retain(|effect| effect.player != player);
        for effect in self
            .effect_store
            .restriction_effects
            .iter_mut()
            .filter(|effect| {
                matches!(&effect.duration,
                    Until::PlayersNextUntapStep { player: crate::target::PlayerFilter::Specific(bound) }
                        | Until::PlayersNextTurn { player: crate::target::PlayerFilter::Specific(bound) }
                        if *bound == player)
                || (effect.controller == player
                    && effect.untap_step_object.is_none()
                    && matches!(
                        effect.duration,
                        Until::YourNextTurn
                            | Until::YourNextTurnEnd
                            | Until::YourNextUpkeep
                            | Until::ControllersNextUntapStep
                            | Until::YourNextUntapStep
                    ))
            })
        {
            effect.duration = Until::YourNextTurnEnd;
            effect.expires_end_of_turn = departing_turn_boundary.saturating_sub(1);
        }
        for effect in self.effect_store.goad_effects.iter_mut().filter(|effect| {
            effect.goaded_by == player
                && matches!(
                    effect.duration,
                    Until::YourNextTurn
                        | Until::YourNextTurnEnd
                        | Until::YourNextUpkeep
                        | Until::ControllersNextUntapStep
                )
        }) {
            effect.duration = Until::YourNextTurnEnd;
            effect.expires_end_of_turn = departing_turn_boundary.saturating_sub(1);
        }
        self.effect_store
            .mana_spend_effects
            .permissions
            .retain(|permission| permission.controller != player);
        let live_replacement_effects = self
            .effect_store
            .replacement_effects
            .effects()
            .iter()
            .map(|effect| effect.id)
            .collect::<HashSet<_>>();
        if let Some(choice) = self.effect_store.pending_replacement_choice.as_mut() {
            choice
                .applicable_effects
                .retain(|effect| live_replacement_effects.contains(effect));
        }
        if self
            .effect_store
            .pending_replacement_choice
            .as_ref()
            .is_some_and(|choice| choice.applicable_effects.is_empty())
        {
            self.effect_store.pending_replacement_choice = None;
        }

        {
            let choices = self.choice_store_mut();
            choices.creature_type_choice_origin.retain(|source, _| !removed_ids.contains(source));
            choices.chosen_color_acquisitions.retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_modes_by_ability
                .retain(|(source, _), _| !removed_ids.contains(source));
            choices
                .chosen_colors
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_color_sets
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_basic_land_types
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_land_types
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_basic_land_type_sequences
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .secret_chosen_subtypes
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .secret_chosen_players
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_creature_types
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_creature_type_sets
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_card_types
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_players
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .copied_player_choices
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_player_sets
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_objects
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_named_options
                .retain(|source, _| !removed_ids.contains(source));
            choices
                .chosen_player_named_options
                .retain(|source, _| !removed_ids.contains(source));
            choices.numeric_acquisitions.retain(|owner,_|!removed_ids.contains(&owner.host));
            choices
                .numbers_chosen_by_source
                .retain(|source, _| !removed_ids.contains(source));
        }

        {
            // On shared turns an active control effect already controls the
            // entire team. Keep it on a surviving member for its duration.
            let successor = departing_team
                .filter(|_| self.shared_team_turns_enabled())
                .and_then(|team| self.primary_player_for_team(team));
            let aux = self.auxiliary_tracking_mut();
            // A pending routing view belongs to the interrupted decision.
            // Player departure invalidates that view before subsequent choices.
            aux.pending_decision_controllers = None;
            aux.player_control_effects.retain_mut(|effect| {
                if effect.active && effect.target == player && let Some(next) = successor {
                    effect.target = next;
                }
                effect.controller != player && effect.target != player
            });
            aux.scoped_player_control_effects.retain_mut(|effect| {
                if effect.target == player && let Some(next) = successor {
                    effect.target = next;
                }
                effect.controller != player && effect.target != player
            });
            aux.combat_choice_control_effects
                .retain(|effect| effect.controller != player);
            aux.vote_control_effects
                .retain(|(controller, _)| *controller != player);
        }

        // Rebuild static effects after owned sources leave and control effects
        // end, before checking which remaining objects are still controlled by
        // a player outside the game.
        self.mark_continuous_state_dirty();
        self.refresh_continuous_state()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;

        // CR 800.4a applies to the controllers after control effects end.
        // Ability entries are independent of the cards that supplied them.
        self.for_each_stack_mut(|stack| {
            stack.retain(|entry| !entry.is_ability || entry.controller != player);
        });
        self.mark_stack_entries_edited();
        self.remove_objects_controlled_by_departed_players(Some(player));

        // Remove future turn and per-player step state. An active player's turn
        // itself continues without that player (CR 800.4j); only priority moves.
        // Keep "that turn" delayed-trigger bindings pointing at the same
        // queued extra turns after the departed player's entries are removed.
        let mut remaining_slot = 0usize;
        let slot_remap = self
            .turn_store
            .extra_turns
            .iter()
            .map(|candidate| {
                (*candidate != player).then(|| {
                    remaining_slot += 1;
                    remaining_slot - 1
                })
            })
            .collect::<Vec<_>>();
        self.effect_store.delayed_triggers.retain_mut(|delayed| {
            let Some(slot) = delayed.bound_extra_turn_index else {
                return true;
            };
            delayed.bound_extra_turn_index = slot_remap.get(slot).copied().flatten();
            delayed.bound_extra_turn_index.is_some()
        });
        let untap_skips = std::mem::take(&mut self.turn_store.extra_turn_untap_skips);
        self.effect_store.restriction_effects.retain_mut(|effect| {
            let Some(slot) = effect.bound_extra_turn_index else { return true; };
            effect.bound_extra_turn_index = slot_remap.get(slot).copied().flatten();
            effect.bound_extra_turn_index.is_some()
        });
        self.turn_store.extra_turn_untap_skips = untap_skips
            .into_iter()
            .filter_map(|slot| slot_remap.get(slot).copied().flatten())
            .collect();
        self.turn_store
            .extra_turn_untap_skip_players
            .retain(|candidate| *candidate != player);
        self.turn_store
            .extra_turns
            .retain(|candidate| *candidate != player);
        self.turn_store
            .extra_turns_after_next_turn
            .retain(|(candidate, _)| *candidate != player);
        self.turn_store.skip_next_turn.remove_all(player);
        self.turn_store
            .skipped_steps
            .retain(|(candidate, _), _| *candidate != player);
        self.turn_store.skip_next_combat_phases.remove(&player);
        self.turn_store
            .pending_combat_phase_skips
            .remove_all(player);
        self.turn_store
            .skip_all_combat_phases_next_turn
            .remove(&player);
        self.turn_store
            .skip_current_turn_combat_phases
            .remove(&player);
        self.turn_store
            .skip_current_turn_main_phases
            .remove(&player);
        self.turn_store.skip_current_turn_draw_step.remove(&player);
        self.turn_store.hand_sizes_at_turn_start.remove(&player);
        self.turn_store
            .combat_damage_assignments
            .retain(|source, assignments| {
                if removed_ids.contains(source) {
                    return false;
                }
                assignments.retain(|recipient, _| !removed_ids.contains(recipient));
                true
            });
        self.turn_store
            .combat_damage_player_assignments
            .retain(|source, (recipient, _)| !removed_ids.contains(source) && *recipient != player);
        self.turn_store.cards_drawn_this_draw_step.remove(&player);

        if let Some(combat) = self.combat.as_mut() {
            combat.remember_blocked_attackers();
            combat
                .blocked_attackers
                .retain(|attacker| !removed_ids.contains(attacker));
            combat
                .attackers
                .retain(|attacker| !removed_ids.contains(&attacker.creature));
            combat.blockers.retain(|attacker, blockers| {
                if removed_ids.contains(attacker) {
                    return false;
                }
                blockers.retain(|blocker| !removed_ids.contains(blocker));
                true
            });
            combat.damage_assignment_order.retain(|attacker, blockers| {
                if removed_ids.contains(attacker) {
                    return false;
                }
                blockers.retain(|blocker| !removed_ids.contains(blocker));
                true
            });
            combat.attacking_bands.retain_mut(|band| {
                band.retain(|creature| !removed_ids.contains(creature));
                !band.is_empty()
            });
            combat
                .had_to_attack_this_combat
                .retain(|creature| !removed_ids.contains(creature));
        }

        // Rule choices pass to the next player in turn order (800.4h). Ordinary
        // object-controlled choices already name the surviving object's
        // controller; this only repairs a pending affected-player choice.
        let replacement_choice_needs_reroute = self
            .effect_store
            .pending_replacement_choice
            .as_ref()
            .is_some_and(|choice| choice.player == player);
        if replacement_choice_needs_reroute {
            if let Some(next) = self.next_player_in_game_after(player) {
                if let Some(choice) = self.effect_store.pending_replacement_choice.as_mut() {
                    choice.player = next;
                }
            } else {
                self.effect_store.pending_replacement_choice = None;
            }
        }
        if had_priority {
            self.turn.priority_player = priority_team
                .and_then(|team| self.primary_player_for_team(team))
                .or_else(|| self.next_player_in_game_after(player));
        }

        let active_player_still_in_game = self
            .player(self.turn.active_player)
            .filter(|candidate| candidate.is_in_game())
            .map(|candidate| candidate.id);
        if self.initiative() == Some(player) {
            // CR 726.4: the active player takes it; if the active player is
            // also leaving, the next player in turn order after the active
            // player does.
            let successor = active_player_still_in_game
                .or_else(|| self.next_player_in_game_after(self.turn.active_player))
                .or_else(|| self.next_player_in_game_after(player));
            self.set_initiative(successor);
            // CR 725.4: the successor takes the initiative, which triggers
            // its venture into Undercity (CR 725.2).
            if let Some(successor) = successor {
                let provenance = self
                    .provenance_graph_mut()
                    .alloc_root_event(crate::events::EventKind::KeywordAction);
                self.queue_trigger_event(
                    provenance,
                    crate::triggers::TriggerEvent::new_with_provenance(
                        crate::events::KeywordActionEvent::new(
                            crate::events::KeywordActionKind::TakeInitiative,
                            successor,
                            crate::ids::ObjectId::from_raw(u64::MAX - 1),
                            1,
                        ),
                        provenance,
                    ),
                );
            }
        }

        self.mark_continuous_state_dirty();
        self.refresh_continuous_state()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        self.synchronize_focused_grand_melee_lane();
        Ok(true)
    }

    /// Keep a Forecast source publicly revealed while it remains in hand and
    /// the current upkeep continues (CR 702.57b).
    pub fn reveal_hand_card_until_upkeep_ends(&mut self, object_id: ObjectId) -> bool {
        if !self
            .object(object_id)
            .is_some_and(|object| object.zone == Zone::Hand)
        {
            return false;
        }
        self.turn_store
            .forecast_revealed_hand_cards
            .insert(object_id)
            .is_none()
    }

    pub fn is_hand_card_revealed_until_upkeep_ends(&self, object_id: ObjectId) -> bool {
        self.turn_store
            .forecast_revealed_hand_cards
            .contains(&object_id)
            && self
                .object(object_id)
                .is_some_and(|object| object.zone == Zone::Hand)
    }

    pub(crate) fn clear_forecast_revealed_hand_cards(&mut self) {
        self.turn_store.forecast_revealed_hand_cards.clear();
    }

    /// Firestorm Phoenix: keep `card` (in `owner`'s hand) publicly revealed
    /// until `owner`'s next turn begins; with `cant_play`, `owner` can't cast
    /// it or play it meanwhile.
    pub fn reveal_hand_card_until_owners_next_turn(
        &mut self,
        card: ObjectId,
        owner: PlayerId,
        cant_play: bool,
    ) -> bool {
        if !self
            .object(card)
            .is_some_and(|object| object.zone == Zone::Hand)
        {
            return false;
        }
        self.turn_store
            .hand_cards_revealed_until_owners_next_turn
            .insert(card, (owner, cant_play));
        self.mark_hidden_cards_publicly_revealed(&[card]);
        true
    }

    pub fn is_hand_card_revealed_until_owners_next_turn(&self, card: ObjectId) -> bool {
        self.turn_store
            .hand_cards_revealed_until_owners_next_turn
            .contains_key(&card)
            && self
                .object(card)
                .is_some_and(|object| object.zone == Zone::Hand)
    }

    /// "... and can't play it" (Firestorm Phoenix).
    pub fn hand_card_cant_be_played_until_owners_next_turn(&self, card: ObjectId) -> bool {
        self.turn_store
            .hand_cards_revealed_until_owners_next_turn
            .get(&card)
            .is_some_and(|(_, cant_play)| *cant_play)
            && self
                .object(card)
                .is_some_and(|object| object.zone == Zone::Hand)
    }

    /// How many turns `player` has taken this game, counting the current one
    /// ("your first, second, or third turn of the game").
    pub fn turns_taken_by(&self, player: PlayerId) -> u32 {
        if self.turn_store.turns_taken.is_empty() {
            return self.estimated_turns_taken_by(player);
        }
        self.turn_store
            .turns_taken
            .get(&player)
            .copied()
            .unwrap_or(0)
    }

    /// Before any turn change is recorded (the game's first turn, or a
    /// scenario that starts mid-game), assume an even rotation that has
    /// reached the current turn number.
    fn estimated_turns_taken_by(&self, player: PlayerId) -> u32 {
        let seats = (self.turn_store.turn_order.len() as u32).max(1);
        let turn_number = self.turn.turn_number.max(1);
        if self.turn_players().contains(&player) {
            turn_number.div_ceil(seats)
        } else {
            turn_number.saturating_sub(1).div_ceil(seats)
        }
    }

    /// Anchor the per-player count to the estimate the first time the turn
    /// changes, so the turn that is ending is counted.
    fn seed_turns_taken(&mut self) {
        if !self.turn_store.turns_taken.is_empty() {
            return;
        }
        let seeded = self
            .turn_store
            .turn_order
            .iter()
            .map(|&player| (player, self.estimated_turns_taken_by(player)))
            .collect();
        self.turn_store.turns_taken = seeded;
    }

    /// The player whose position in turn order the next normal turn is
    /// counted from (CR 500.7): the active player, unless the current turn is
    /// an extra turn, in which case the player of the last normal turn.
    pub(crate) fn normal_turn_order_anchor(&self) -> PlayerId {
        if self.turn_store.current_turn_is_extra {
            self.turn_store
                .normal_turn_anchor
                .unwrap_or(self.turn.active_player)
        } else {
            self.turn.active_player
        }
    }

    /// Advances to the next turn.
    ///
    /// Turn order rules:
    /// 1. If there are extra turns queued, the most recently created one is considered first
    /// 2. If any candidate turn should be skipped, it is skipped (and removed from the skip list)
    /// 3. Otherwise, proceed to the next player in turn order
    /// The player who would begin the next turn if the current turn ended
    /// now, following `next_turn_single_lane`'s selection: extra turns queued
    /// after that player's next turn, the extra-turn queue, extra-turn skips
    /// and pending turn skips. `None` for Grand Melee and shared team turns,
    /// whose turn players are selected per lane or per team.
    pub fn upcoming_turn_player(&self) -> Option<PlayerId> {
        if self.grand_melee.is_some()
            || self.shared_team_turns_enabled()
            || self.turn_store.turn_order.is_empty()
        {
            return None;
        }
        let completed_turn = self.turn.turn_number;
        let completed_players = self.turn_players();
        let mut extra_turns = self.turn_store.extra_turns.clone();
        for (player, created_turn) in &self.turn_store.extra_turns_after_next_turn {
            if completed_turn > *created_turn && completed_players.contains(player) {
                extra_turns.push(self.team_turn_representative(*player));
            }
        }
        let mut skips = self.turn_store.skip_next_turn.clone();
        let order = &self.turn_store.turn_order;
        let anchor = self.normal_turn_order_anchor();
        let current_index = order.iter().position(|&player| player == anchor).unwrap_or(0);
        let mut normal_index = (current_index + 1) % order.len();
        let max_iterations = order
            .len()
            .saturating_mul(16)
            .saturating_add(extra_turns.len().saturating_mul(2))
            .saturating_add(16);
        for _ in 0..max_iterations {
            let (candidate, is_extra_turn) = if let Some(extra_turn) = extra_turns.pop() {
                (self.team_turn_representative(extra_turn), true)
            } else {
                let player = order[normal_index];
                normal_index = (normal_index + 1) % order.len();
                (player, false)
            };
            let skipped = !self
                .player(candidate)
                .is_some_and(|player| player.is_in_game())
                || (is_extra_turn && self.player_skips_extra_turn(candidate))
                || skips.remove(&candidate);
            if !skipped {
                return Some(candidate);
            }
        }
        None
    }

    pub fn next_turn(&mut self) {
        self.turn_store.turn_begin_skip_declined.clear();
        self.turn_store.draw_step_skip_declined.clear();
        self.queue_extra_turns_after_completed_turn();
        if self.grand_melee.is_some() {
            self.next_grand_melee_turn();
            return;
        }
        self.next_turn_single_lane();
    }

    /// CR 500.7: an extra turn scheduled "after that player's next turn" is
    /// added as that turn ends, so it is taken directly after it.
    fn queue_extra_turns_after_completed_turn(&mut self) {
        if self.turn_store.extra_turns_after_next_turn.is_empty() {
            return;
        }
        let completed_turn = self.turn.turn_number;
        let completed_players = self.turn_players();
        let mut due = Vec::new();
        self.turn_store
            .extra_turns_after_next_turn
            .retain(|(player, created_turn)| {
                let is_due = completed_turn > *created_turn && completed_players.contains(player);
                if is_due {
                    due.push(*player);
                }
                !is_due
            });
        for player in due {
            let turn_player = self.team_turn_representative(player);
            self.turn_store.extra_turns.push(turn_player);
        }
    }

    pub(crate) fn next_turn_single_lane(&mut self) {
        self.next_turn_single_lane_with_extra_turn_override(None);
    }

    /// Advance one single-lane turn while optionally overriding the provenance
    /// inferred from the ordinary extra-turn queue.
    ///
    /// Grand Melee uses that queue internally to focus a lane, including for
    /// normal turns, so it supplies the lane's authoritative provenance here.
    pub(crate) fn next_turn_single_lane_with_extra_turn_override(
        &mut self,
        extra_turn_override: Option<bool>,
    ) {
        self.try_next_turn_single_lane_with_extra_turn_override(extra_turn_override)
            .expect("beginning a turn requires successful continuous discovery");
    }

    pub(crate) fn try_next_turn_single_lane_with_extra_turn_override(
        &mut self,
        extra_turn_override: Option<bool>,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        let checkpoint = self.clone();
        let completed_turn_players = self.turn_players();
        let completed_turn_players_for_durations = completed_turn_players.clone();
        self.seed_turns_taken();
        // CR 500.7: an extra turn is inserted after the turn that created it;
        // normal turn order resumes from the last normal turn's player.
        let turn_order_anchor = self.normal_turn_order_anchor();
        let mut normal_anchor = turn_order_anchor;
        let current_index = self
            .turn_store
            .turn_order
            .iter()
            .position(|&player| player == turn_order_anchor)
            .unwrap_or(0);
        let mut normal_index = (current_index + 1) % self.turn_store.turn_order.len();
        let mut selected_extra_turn_slot = None;
        let (next_player, selected_from_extra_turn_queue) = loop {
            let (candidate, is_extra_turn) =
                if let Some(extra_turn) = self.turn_store.extra_turns.pop() {
                    selected_extra_turn_slot = Some(self.turn_store.extra_turns.len());
                    (self.team_turn_representative(extra_turn), true)
                } else if self.shared_team_turns_enabled() {
                    let player = self
                        .next_team_turn_representative_after(normal_anchor)
                        .expect("a shared-turn game must retain an in-game team");
                    normal_anchor = player;
                    (player, false)
                } else {
                    let player = self.turn_store.turn_order[normal_index];
                    normal_index = (normal_index + 1) % self.turn_store.turn_order.len();
                    (player, false)
                };

            let skipped = !self
                .player(candidate)
                .is_some_and(|player| player.is_in_game())
                || (extra_turn_override.unwrap_or(is_extra_turn)
                    && self.player_skips_extra_turn(candidate))
                || self.consume_team_turn_skip(candidate);
            if skipped {
                // CR 614.10a: a skipped extra turn never happens, so "that
                // turn" delayed triggers bound to it cease to exist.
                if let Some(slot) = selected_extra_turn_slot.take() {
                    self.effect_store
                        .delayed_triggers
                        .retain(|delayed| delayed.bound_extra_turn_index != Some(slot));
                    self.turn_store.extra_turn_untap_skips.retain(|bound| *bound != slot);
                    self.effect_store.restriction_effects.retain(|effect| effect.bound_extra_turn_index != Some(slot));
                }
                continue;
            }
            break (candidate, is_extra_turn);
        };
        // The extra turn a "that turn" delayed trigger waited for begins now:
        // bind it to this turn's number so it can fire during this turn only.
        if let Some(slot) = selected_extra_turn_slot
            && let Some(position) = self
                .turn_store
                .extra_turn_untap_skips
                .iter()
                .position(|bound| *bound == slot)
        {
            // "Skip the untap step of that turn": this is that turn.
            self.turn_store.extra_turn_untap_skips.remove(position);
            let tally = self
                .turn_store
                .skipped_steps
                .entry((next_player, Step::Untap))
                .or_default();
            *tally = tally.saturating_add(1);
        }
        if let Some(slot) = selected_extra_turn_slot {
            let turn_number = self.turn.turn_number.saturating_add(1);
            for effect in self.effect_store.restriction_effects.iter_mut()
                .filter(|effect| effect.bound_extra_turn_index == Some(slot))
            {
                effect.bound_extra_turn_index = None;
                effect.expires_end_of_turn = turn_number;
            }
            for delayed in self
                .effect_store
                .delayed_triggers
                .iter_mut()
                .filter(|delayed| delayed.bound_extra_turn_index == Some(slot))
            {
                delayed.bound_extra_turn_index = None;
                delayed.not_before_turn = Some(turn_number);
                delayed.expires_at_turn = Some(turn_number);
            }
        }

        // Reset turn state
        self.turn_store.current_turn_is_extra =
            extra_turn_override.unwrap_or(selected_from_extra_turn_queue);
        self.turn_store.normal_turn_anchor = Some(if self.turn_store.current_turn_is_extra {
            turn_order_anchor
        } else {
            next_player
        });
        if self.turn_store.current_turn_is_extra
            && let Some(position) = self
                .turn_store
                .extra_turn_untap_skip_players
                .iter()
                .position(|bound| *bound == next_player)
        {
            self.turn_store.extra_turn_untap_skip_players.remove(position);
            let tally = self
                .turn_store
                .skipped_steps
                .entry((next_player, Step::Untap))
                .or_default();
            *tally = tally.saturating_add(1);
        }
        self.turn.active_player = next_player;
        self.turn.priority_player = Some(next_player);
        self.turn.turn_number = self.turn.turn_number.saturating_add(1);
        for player in self.turn_players() {
            let tally = self.turn_store.turns_taken.entry(player).or_insert(0);
            *tally = tally.saturating_add(1);
            if self.turn_store.current_turn_is_extra {
                self.turn_store.players_who_began_extra_turn.insert(player);
            }
        }
        // CR 723.1: controlling a turn lasts through every cleanup step.
        // Expire it only when the next actual (non-skipped) turn begins.
        let new_turn = self.turn.turn_number;
        self.auxiliary_tracking_mut()
            .player_control_effects
            .retain(|effect| {
                !matches!(effect.duration, PlayerControlDuration::WholeTurn)
                    || !effect.active
                    || effect.expires_on_turn.is_none_or(|turn| turn >= new_turn)
            });
        self.refresh_range_of_influence_snapshot();
        self.turn.phase = Phase::Beginning;
        self.turn.step = Some(Step::Untap);
        self.finish_draw_step_tracking();
        self.turn_store.combat_phases_started_this_turn = 0;
        self.turn_store.main_phases_started_this_turn = 0;
        self.turn_store.upkeep_steps_started_this_turn = 0;
        self.turn_store.end_steps_started_this_turn = 0;
        self.turn_store.untapped_at_turn_start = self
            .battlefield
            .iter()
            .copied()
            .filter(|&id| !self.is_tapped(id))
            .collect();
        self.turn_store.additional_phases.clear();
        self.turn_store.additional_phase_orders.clear();
        self.turn_store.added_combat_order = None;
        self.turn_store.additional_phase_only_steps.clear();
        self.turn_store.phase_schedule_continuation = None;
        self.turn_store.additional_phase_continuation = None;
        self.turn_store.skip_current_turn_combat_phases.clear();
        self.turn_store.skip_next_combat_phases.clear();
        // "Skips all combat phases of their next turn" covers every combat
        // phase of that turn, including additional ones (CR 500.11).
        if self
            .turn_store
            .skip_all_combat_phases_next_turn
            .remove(&next_player)
            .is_some()
        {
            self.turn_store
                .skip_current_turn_combat_phases
                .insert(next_player);
        }
        self.turn_store.skip_current_turn_main_phases.clear();
        self.turn_store.skip_current_turn_draw_step.clear();
        self.turn_store.added_steps.clear();
        self.turn_store.pending_added_steps.clear();
        self.turn_store.active_added_step = None;
        self.turn_store.added_step_continuation = None;
        self.turn_store.no_combat_damage_this_turn.clear();
        self.turn_store.no_combat_damage_this_combat.clear();
        self.clear_forecast_revealed_hand_cards();
        // "Until that player's next turn" ends as that player's turn begins.
        self.turn_store
            .hand_cards_revealed_until_owners_next_turn
            .retain(|_, (owner, _)| *owner != next_player);
        self.set_planar_controller(next_player);
        self.reset_planar_rolls_for_turn();

        for (_, history) in self.turn_store.departed_player_history.iter_mut() {
            if self.turn.turn_number >= history.last_turn_expires_before_turn {
                history.last_turn_history = None;
            }
        }

        // Clear turn-based tracking
        self.turn_store.entered_battlefield_last_turn = self
            .turn_store
            .turn_history
            .entered_battlefield_snapshots_this_turn();
        let max_spells_cast_by_completed_teammate = completed_turn_players
            .iter()
            .map(|player| self.turn_store.turn_history.spells_cast_by_player(*player))
            .max()
            .unwrap_or(0);
        self.turn_store.spells_cast_last_turn_total =
            self.turn_store.turn_history.total_spells_cast_this_turn();
        let completed_turn_history = std::mem::take(&mut self.turn_store.turn_history);
        self.turn_store.turn_history.ability_activation_counts = Some(Default::default());
        self.turn_store.turn_history.draw_occurrences = Some(Default::default());
        // "Your last combat" is usually on an earlier turn, so this record
        // outlives the turn it was made in.
        self.turn_store.turn_history.last_combat_attacked_players =
            completed_turn_history.last_combat_attacked_players.clone();
        let completed_turn_number = self.turn.turn_number.saturating_sub(1);
        for player in completed_turn_players {
            self.turn_store
                .last_turn_history_by_player
                .insert(player, completed_turn_history.clone());
            self.turn_store
                .last_completed_turn_by_player
                .insert(player, completed_turn_number);
        }
        self.turn_store.previous_turn_history = completed_turn_history;
        self.turn_store.turn_history.monarch_at_turn_start = self.monarch();
        // CR 502.2 / 731.2: the check itself happens in the untap step, which
        // may be skipped; record the previous turn's count for it.
        self.turn_store.pending_day_night_check = Some(max_spells_cast_by_completed_teammate);
        self.auxiliary_tracking_mut().simultaneous_library_placements.clear();
        self.turn_store.grant_cast_uses_this_turn.clear();
        self.turn_store.cast_spell_lki.clear();
        self.turn_store.next_cast_zone_replacements.clear();
        self.turn_store.departed_ability_entries.clear();
        self.cleanup_custom_statuses_end_of_turn();
        self.battlefield_flags_mut()
            .saddled_until_end_of_turn
            .clear();
        {
            let transients = self.combat_transients_mut();
            transients.ninjutsu_attack_targets.clear();
            transients.sneak_attack_targets.clear();
            transients.combat_damage_player_batch_hits.clear();
            transients.speed_increase_triggered_this_turn.clear();
        }

        // Activate any pending player-control effects for the new active player.
        for player in self.turn_players() {
            self.activate_pending_player_control(player);
        }

        let active_players = self.turn_players();
        self.effect_store
            .grant_registry
            .expire_at_turn_start(self.turn.turn_number, &active_players);
        self.effect_store
            .replacement_effects
            .expire_at_turn_start(self.turn.turn_number, &active_players);
        self.effect_store.continuous_effects.expire_at_turn_start(
            self.turn.turn_number,
            &active_players,
        );
        self.effect_store.prevention_effects.expire_at_turn_start(
            self.turn.turn_number,
            &completed_turn_players_for_durations,
            &active_players,
        );
        // Bind a delayed ability's end-of-next-turn duration to the actual
        // next turn of its controller, including inserted or skipped turns.
        for delayed in self.effect_store.delayed_triggers.iter_mut() {
            if delayed.expires_after_controller_turn_after.is_some_and(|anchor|
                self.turn.turn_number > anchor && active_players.contains(&delayed.duration_owner()))
            {
                delayed.expires_at_turn = Some(self.turn.turn_number);
                delayed.expires_after_controller_turn_after = None;
            }
        }
        self.correct_next_turn_end_predictions(&active_players);

        // Begin the shared turn independently for each active player.
        for player in self.turn_players() {
            if let Some(player) = self.player_mut(player) {
                player.begin_turn();
            }
        }
        self.record_turn_start_hand_sizes();

        // Turn-relative durations can change control exactly at this boundary.
        // Reconcile them before the untap step establishes which permanents
        // have been continuously controlled since this turn began (CR 302.6).
        if let Err(error) = self.refresh_continuous_state() {
            self.restore_execution_checkpoint(checkpoint, false);
            return Err(error);
        }
        self.establish_turn_start_continuous_control();
        self.activate_restrictions_starting_this_turn();

        // Printed static restrictions can switch on or off solely because the
        // turn changed (for example, "can't attack during extra turns").
        // Those abilities do not create entries in `restriction_effects`, so
        // `activate_restrictions_starting_this_turn` has no reason to rebuild
        // the cant tracker for them. Keep direct legality queries made at the
        // new-turn boundary in sync with the newly selected turn.
        self.update_cant_effects();
        Ok(())
    }

    /// CR 302.6 is tied to the beginning of an actual turn, not to untapping.
    /// The guard prevents added untap steps and resumed choice prompts from
    /// clearing sickness on permanents acquired later in the same turn.
    pub fn establish_turn_start_continuous_control(&mut self) {
        if self.turn_store.continuous_control_turn_started == Some(self.turn.turn_number) {
            return;
        }
        self.turn_store.continuous_control_turn_started = Some(self.turn.turn_number);
        self.turn_store.turn_history.monarch_at_turn_start = self.monarch();
        let active = self.turn_players();
        let ids: Vec<_> = self
            .battlefield
            .iter()
            .copied()
            .filter(|id| {
                self.current_controller(*id)
                    .is_some_and(|player| active.contains(&player))
            })
            .collect();
        for id in ids {
            self.remove_summoning_sickness(id);
        }
    }

    pub fn record_turn_start_hand_sizes(&mut self) {
        self.turn_store.hand_sizes_at_turn_start = self
            .players
            .iter()
            .filter(|player| player.is_in_game())
            .map(|player| (player.id, player.hand.len()))
            .collect();
        self.turn_store.turn_history.untapped_lands_at_turn_start = self
            .battlefield
            .iter()
            .copied()
            .filter_map(|object_id| {
                let object = self.object(object_id)?;
                (object.card_types.contains(&CardType::Land) && !self.is_tapped(object_id))
                    .then(|| self.controller_of(object))
            })
            .fold(im::HashMap::new(), |mut counts, controller| {
                let tally = counts.entry(controller).or_insert(0u32);
                *tally = tally.saturating_add(1);
                counts
            });
    }

    /// Re-anchor predicted "until the end of your next turn" durations as a
    /// turn begins, so an extra turn inserted after the effect was created
    /// doesn't end it early (CR 611.2a, 500.7).
    fn correct_next_turn_end_predictions(&mut self, active_players: &[PlayerId]) {
        use crate::continuous::next_turn_end_prediction_correction as correction;
        use crate::effect::Until;

        let turn = self.turn.turn_number;
        let in_game: Vec<PlayerId> = self
            .players
            .iter()
            .filter(|player| player.is_in_game())
            .map(|player| player.id)
            .collect();
        self.effect_store
            .continuous_effects
            .correct_next_turn_end_predictions(turn, active_players, &in_game);
        for effect in self
            .effect_store
            .restriction_effects
            .iter_mut()
            .filter(|effect| {
                matches!(effect.duration, Until::YourNextTurnEnd) && !effect.is_pending()
            })
        {
            if let Some(expires) = correction(
                effect.expires_end_of_turn,
                effect.controller,
                turn,
                active_players,
                &in_game,
            ) {
                effect.expires_end_of_turn = expires;
            }
        }
        for effect in self
            .effect_store
            .goad_effects
            .iter_mut()
            .filter(|effect| matches!(effect.duration, Until::YourNextTurnEnd))
        {
            if let Some(expires) = correction(
                effect.expires_end_of_turn,
                effect.goaded_by,
                turn,
                active_players,
                &in_game,
            ) {
                effect.expires_end_of_turn = expires;
            }
        }
        for effect in self
            .effect_store
            .temporary_spell_cost_reductions
            .iter_mut()
            .filter(|effect| matches!(effect.duration, Until::YourNextTurnEnd))
        {
            if let Some(expires) = correction(
                effect.expires_end_of_turn,
                effect.duration_controller,
                turn,
                active_players,
                &in_game,
            ) {
                effect.expires_end_of_turn = expires;
            }
        }
    }

    pub fn mark_main_phase_started(&mut self) {
        self.turn_store.main_phases_started_this_turn = self
            .turn_store
            .main_phases_started_this_turn
            .saturating_add(1);
    }

    pub fn mark_combat_phase_started(&mut self) {
        self.mark_continuous_state_dirty();
        if let Some(combat) = self.combat.as_mut() {
            combat.last_attack_declaration_step_players = None;
        }
        self.turn_store.combat_phases_started_this_turn = self
            .turn_store
            .combat_phases_started_this_turn
            .saturating_add(1);
        // "You control target opponent during their next combat phase"
        // (CR 723.1): control begins as that player's combat phase begins.
        let turn_players = self.turn_players();
        if self
            .auxiliary_tracking
            .player_control_effects
            .iter()
            .any(|effect| {
                !effect.active
                    && matches!(effect.start, PlayerControlStart::NextCombatPhase)
                    && turn_players.contains(&effect.target)
            })
        {
            for effect in &mut self.auxiliary_tracking_mut().player_control_effects {
                if !effect.active
                    && matches!(effect.start, PlayerControlStart::NextCombatPhase)
                    && turn_players.contains(&effect.target)
                {
                    effect.active = true;
                }
            }
        }
    }

    /// End control that lasted "during their next combat phase" as that
    /// combat phase ends.
    pub(crate) fn end_combat_phase_player_control(&mut self) {
        if !self.auxiliary_tracking.player_control_effects.iter().any(|effect| {
            effect.active && matches!(effect.duration, PlayerControlDuration::ThroughCombatPhase)
        }) {
            return;
        }
        self.auxiliary_tracking_mut()
            .player_control_effects
            .retain(|effect| {
                !(effect.active
                    && matches!(effect.duration, PlayerControlDuration::ThroughCombatPhase))
            });
    }

    /// Add a player-control effect.
    pub fn add_player_control(
        &mut self,
        controller: PlayerId,
        target: PlayerId,
        start: PlayerControlStart,
        duration: PlayerControlDuration,
        source: Option<StableId>,
    ) {
        if matches!(duration, PlayerControlDuration::UntilSourceLeaves)
            && source.is_some_and(|stable| !self.is_source_on_battlefield(stable))
        {
            return;
        }

        let current_turn = self.turn.turn_number;
        let aux = self.auxiliary_tracking_mut();
        aux.player_control_timestamp = aux.player_control_timestamp.saturating_add(1);
        let mut effect = PlayerControlEffect {
            controller,
            target,
            start,
            duration,
            source,
            timestamp: aux.player_control_timestamp,
            active: matches!(start, PlayerControlStart::Immediate),
            expires_on_turn: None,
        };

        if effect.active
            && matches!(
                duration,
                PlayerControlDuration::UntilEndOfTurn | PlayerControlDuration::WholeTurn
            )
        {
            effect.expires_on_turn = Some(current_turn);
        }

        aux.player_control_effects.push(effect);
    }

    /// Players entitled to private information visible to `player` under
    /// CR 722.4. In-game information is shared with that player's controller;
    /// outside-the-game information remains visible only to `player`.
    pub fn private_information_viewers_for(
        &self,
        player: PlayerId,
        zone: crate::zone::Zone,
    ) -> Vec<PlayerId> {
        let controller = self.controlling_player_for(player);
        if zone == crate::zone::Zone::OutsideGame || controller == player {
            return vec![player];
        }
        // Put the rules player last so single-window frontends retain that
        // identity while still publishing an audit/open event for both.
        vec![controller, player]
    }

    /// A resumed instruction rebuilds its active scopes from the checkpoint.
    /// Pending routing must not become another active, independently-lived scope.
    pub fn clear_pending_decision_controllers(&mut self) {
        if self.auxiliary_tracking.pending_decision_controllers.is_some() {
            self.auxiliary_tracking_mut().pending_decision_controllers = None;
        } else {
            self.zone_view_changes.record(());
        }
    }

    /// Capture routing at the prompt before instruction scopes unwind. Capture
    /// resolved players, not effect tokens: source departure or a prior prefix
    /// may change applicability relative to the rolled-back physical state.
    pub(crate) fn capture_pending_decision_controllers(&mut self) {
        // The innermost owner captured the actual prompt. An outer owner
        // observing the same suspension must not replace it after scopes unwind.
        if self
            .auxiliary_tracking
            .pending_decision_controllers
            .is_some()
        {
            return;
        }
        let controllers = self
            .players
            .iter()
            .map(|player| (player.id, self.controlling_player_for(player.id)))
            .collect();
        self.auxiliary_tracking_mut().pending_decision_controllers = Some(controllers);
    }

    /// Transfer the actual prompt routing from a staged transaction without
    /// committing its provisional physical state. The outer owner still rolls
    /// back its own checkpoint and retains this view only for pending success.
    pub(crate) fn retain_pending_decision_controllers_from(&mut self, staged: &mut GameState) {
        self.auxiliary_tracking_mut().pending_decision_controllers = staged
            .auxiliary_tracking_mut()
            .pending_decision_controllers
            .take();
    }

    /// Restore physical state while retaining only an actual pending decision's
    /// routing view. Errors never retain a partial execution's routing state.
    pub fn restore_execution_checkpoint(&mut self, checkpoint: GameState, pending: bool) {
        let controllers = if pending {
            self.auxiliary_tracking_mut()
                .pending_decision_controllers
                .take()
        } else {
            None
        };
        *self = checkpoint;
        self.auxiliary_tracking_mut().pending_decision_controllers = controllers;
    }

    /// Add a player-control effect for the currently resolving instruction.
    ///
    /// The returned token should be passed to `remove_scoped_player_control`
    /// when the instruction finishes. Interactive prompts may intentionally
    /// leave the scope present in the partial game state so UI snapshots can
    /// route the pending decision to the controlling player.
    pub fn add_scoped_player_control(
        &mut self,
        controller: PlayerId,
        target: PlayerId,
        source: Option<ObjectId>,
    ) -> u64 {
        let source = source.and_then(|id| self.object(id).map(|obj| obj.stable_id));
        let aux = self.auxiliary_tracking_mut();
        aux.player_control_timestamp = aux.player_control_timestamp.saturating_add(1);
        let timestamp = aux.player_control_timestamp;
        aux.scoped_player_control_effects
            .push(ScopedPlayerControlEffect {
                controller,
                target,
                source,
                timestamp,
            });
        timestamp
    }

    /// True when a resolution-bounded player-control record is in force, so a
    /// suspended resolution must capture its routing before rolling back.
    pub(crate) fn has_active_resolution_player_control(&self) -> bool {
        self.auxiliary_tracking.player_control_effects.iter().any(|effect| {
            effect.active
                && matches!(
                    effect.duration,
                    PlayerControlDuration::UntilSourceFinishesResolving
                )
        })
    }

    /// CR 722: "you control the player while that spell is resolving" starts
    /// as the stack entry whose source identity is `source` begins resolving.
    pub(crate) fn begin_resolution_player_control(&mut self, source: StableId) {
        let waiting = |effect: &PlayerControlEffect| {
            !effect.active
                && matches!(effect.start, PlayerControlStart::WhenSourceResolves)
                && effect.source == Some(source)
        };
        if !self
            .auxiliary_tracking
            .player_control_effects
            .iter()
            .any(|effect| waiting(effect))
        {
            return;
        }
        for effect in &mut self.auxiliary_tracking_mut().player_control_effects {
            if waiting(&*effect) {
                effect.active = true;
            }
        }
    }

    /// End every resolution-bounded control record of the entry that just
    /// finished resolving, and drop waiting records whose spell is no longer
    /// on the stack (countered, or otherwise left without resolving).
    pub(crate) fn finish_resolution_player_control(&mut self, source: Option<StableId>) {
        if !self
            .auxiliary_tracking
            .player_control_effects
            .iter()
            .any(|effect| {
                matches!(
                    effect.duration,
                    PlayerControlDuration::UntilSourceFinishesResolving
                )
            })
        {
            return;
        }
        let on_stack: HashSet<StableId> = self
            .stack
            .iter()
            .filter(|entry| !entry.is_ability)
            .filter_map(|entry| self.object(entry.object_id).map(|object| object.stable_id))
            .collect();
        self.auxiliary_tracking_mut()
            .player_control_effects
            .retain(|effect| {
                if !matches!(
                    effect.duration,
                    PlayerControlDuration::UntilSourceFinishesResolving
                ) {
                    return true;
                }
                let Some(effect_source) = effect.source else {
                    return false;
                };
                if source == Some(effect_source) {
                    return false;
                }
                effect.active || on_stack.contains(&effect_source)
            });
    }

    /// Remove a resolving-scope player-control effect.
    pub fn remove_scoped_player_control(&mut self, token: u64) {
        self.auxiliary_tracking_mut()
            .scoped_player_control_effects
            .retain(|effect| effect.timestamp != token);
    }

    /// A player controlling someone else cannot have them access their
    /// sideboard (CR 724.4, MTR 3.16).
    pub(crate) fn can_access_own_sideboard(&self, player: PlayerId) -> bool {
        self.controlling_player_for(player) == player
    }

    /// Return the controlling player for the given player, if any effect applies.
    ///
    /// CR 723.5: if the controller is itself controlled by another player,
    /// that player makes the decisions instead (followed until a fixed point
    /// or a repeat).
    pub fn controlling_player_for(&self, player: PlayerId) -> PlayerId {
        let mut current = self.direct_controlling_player_for(player);
        if current == player {
            return current;
        }
        let mut visited = vec![player, current];
        loop {
            let next = self.direct_controlling_player_for(current);
            if next == current || visited.contains(&next) {
                return current;
            }
            visited.push(next);
            current = next;
        }
    }

    fn direct_controlling_player_for(&self, player: PlayerId) -> PlayerId {
        let mut best: Option<(PlayerId, u64)> = None;
        for effect in &self.auxiliary_tracking.player_control_effects {
            if !effect.active
                || (effect.target != player
                    && !(self.shared_team_turns_enabled()
                        && self.are_teammates(effect.target, player)))
            {
                continue;
            }
            if matches!(effect.duration, PlayerControlDuration::UntilSourceLeaves)
                && effect
                    .source
                    .is_some_and(|stable| !self.is_source_on_battlefield(stable))
            {
                continue;
            }
            // CR 800.4b: a player who has left the game can't control another player.
            if !self
                .player(effect.controller)
                .is_some_and(|candidate| candidate.is_in_game())
            {
                continue;
            }
            if best.is_none_or(|(_, timestamp)| effect.timestamp > timestamp) {
                best = Some((effect.controller, effect.timestamp));
            }
        }

        for effect in &self.auxiliary_tracking.scoped_player_control_effects {
            if effect.target != player
                && !(self.shared_team_turns_enabled() && self.are_teammates(effect.target, player))
            {
                continue;
            }
            if effect
                .source
                .is_some_and(|stable| !self.is_source_on_battlefield(stable))
            {
                continue;
            }
            if !self
                .player(effect.controller)
                .is_some_and(|candidate| candidate.is_in_game())
            {
                continue;
            }
            if best.is_none_or(|(_, timestamp)| effect.timestamp > timestamp) {
                best = Some((effect.controller, effect.timestamp));
            }
        }

        let controller = self
            .auxiliary_tracking
            .pending_decision_controllers
            .as_ref()
            .and_then(|controllers| controllers.iter().find(|(target, _)| *target == player))
            .map(|(_, controller)| *controller)
            .unwrap_or_else(|| best.map(|(controller, _)| controller).unwrap_or(player));
        if self
            .player(controller)
            .is_some_and(|candidate| candidate.is_in_game())
        {
            controller
        } else {
            // Rule choices that still need a player after the named player has
            // left pass to the next player in turn order (CR 800.4h). Object-
            // controlled choices normally arrive here already attributed to
            // that object's surviving controller (CR 800.4g).
            self.next_player_in_game_after(player).unwrap_or(player)
        }
    }

    /// Activate pending player-control effects for the current active player.
    pub fn activate_pending_player_control(&mut self, active_player: PlayerId) {
        let current_turn = self.turn.turn_number;
        let active_players = if self.shared_team_turns_enabled() {
            self.active_players()
        } else {
            vec![active_player]
        };
        for effect in &mut self.auxiliary_tracking_mut().player_control_effects {
            if effect.active {
                continue;
            }
            if !matches!(effect.start, PlayerControlStart::NextTurn) {
                continue;
            }
            if !active_players.contains(&effect.target) {
                continue;
            }

            effect.active = true;
            if matches!(
                effect.duration,
                PlayerControlDuration::UntilEndOfTurn | PlayerControlDuration::WholeTurn
            ) {
                effect.expires_on_turn = Some(current_turn);
            }
        }
    }

    /// Cleanup player-control effects that expire at end of turn.
    pub fn cleanup_player_control_end_of_turn(&mut self) {
        let current_turn = self.turn.turn_number;
        let battlefield_sources: HashSet<StableId> = self
            .battlefield
            .iter()
            .filter_map(|&id| self.object(id).map(|obj| obj.stable_id))
            .collect();
        self.auxiliary_tracking_mut()
            .player_control_effects
            .retain(|effect| {
                if matches!(effect.duration, PlayerControlDuration::UntilEndOfTurn)
                    && effect.expires_on_turn == Some(current_turn)
                {
                    return false;
                }
                if matches!(effect.duration, PlayerControlDuration::UntilSourceLeaves)
                    && effect
                        .source
                        .is_some_and(|stable| !battlefield_sources.contains(&stable))
                {
                    return false;
                }
                true
            });
    }

    /// Add a combat-choice control effect that lasts until end of turn.
    pub fn add_combat_choice_control(
        &mut self,
        controller: PlayerId,
        choose_attackers: bool,
        choose_blockers: bool,
    ) {
        let current_turn = self.turn.turn_number;
        let aux = self.auxiliary_tracking_mut();
        aux.combat_choice_control_timestamp = aux.combat_choice_control_timestamp.saturating_add(1);
        aux.combat_choice_control_effects
            .push(CombatChoiceControlEffect {
                controller,
                choose_attackers,
                choose_blockers,
                expires_on_turn: current_turn,
                timestamp: aux.combat_choice_control_timestamp,
            });
    }

    /// "This turn, instead of declaring blockers, each defending player
    /// chooses any number of creatures they control and divides them into
    /// piles ..." (Camouflage): this turn's blocks come from a random pile
    /// assignment.
    pub fn declare_blockers_by_random_piles_this_turn(&mut self) {
        let current_turn = self.turn.turn_number;
        self.auxiliary_tracking_mut().random_pile_block_turn = Some(current_turn);
    }

    pub fn blockers_declared_by_random_piles_this_turn(&self) -> bool {
        self.auxiliary_tracking.random_pile_block_turn == Some(self.turn.turn_number)
    }

    fn combat_choice_controller_for(&self, choose_attackers: bool) -> Option<PlayerId> {
        let mut best: Option<&CombatChoiceControlEffect> = None;
        for effect in &self.auxiliary_tracking.combat_choice_control_effects {
            if effect.expires_on_turn != self.turn.turn_number {
                continue;
            }
            if choose_attackers && !effect.choose_attackers {
                continue;
            }
            if !choose_attackers && !effect.choose_blockers {
                continue;
            }
            if best.is_none_or(|current| effect.timestamp > current.timestamp) {
                best = Some(effect);
            }
        }
        if let Some(effect) = best {
            return Some(effect.controller);
        }
        // "The attacking player chooses how each creature blocks each
        // combat." (Invasion Plans): a standing rule while such a permanent
        // is on the battlefield; the attacking player is the active player
        // (CR 506.2).
        if !choose_attackers
            && self.battlefield.iter().any(|&id| {
                self.object_has_static_ability_id(
                    id,
                    crate::static_abilities::StaticAbilityId::AttackingPlayerChoosesBlocks,
                )
            })
        {
            return Some(self.turn.active_player);
        }
        None
    }

    pub fn combat_choice_controller_for_attackers(&self) -> Option<PlayerId> {
        self.combat_choice_controller_for(true)
    }

    pub fn combat_choice_controller_for_blockers(&self) -> Option<PlayerId> {
        self.combat_choice_controller_for(false)
    }

    /// "You choose how each player votes this turn." (Illusion of Choice):
    /// `controller` makes every vote choice for the rest of this turn.
    pub fn add_vote_control_this_turn(&mut self, controller: PlayerId) {
        let current_turn = self.turn.turn_number;
        self.auxiliary_tracking_mut()
            .vote_control_effects
            .push((controller, current_turn));
    }

    /// The player who chooses how each player votes this turn, if any; the
    /// most recent such effect wins.
    pub fn vote_controller_this_turn(&self) -> Option<PlayerId> {
        let current_turn = self.turn.turn_number;
        self.auxiliary_tracking
            .vote_control_effects
            .iter()
            .rev()
            .find(|(_, turn)| *turn == current_turn)
            .map(|(controller, _)| *controller)
    }

    /// "Until end of turn, you may tap lands you don't control for mana."
    /// (Piracy): `restrictions` bind the mana produced through it.
    pub fn grant_tap_uncontrolled_lands_for_mana_this_turn(
        &mut self,
        player: PlayerId,
        restrictions: Vec<crate::ability::ManaUsageRestriction>,
    ) {
        let current_turn = self.turn.turn_number;
        let permissions = &mut self.auxiliary_tracking_mut().uncontrolled_land_mana_permissions;
        permissions.retain(|permission| permission.turn == current_turn);
        permissions.push(super::UncontrolledLandManaPermission {
            player,
            turn: current_turn,
            mana_usage_restrictions: restrictions,
        });
        self.bump_mutation_revision();
    }

    /// Whether any player may tap lands they don't control for mana this turn.
    pub fn any_uncontrolled_land_mana_permission(&self) -> bool {
        let current_turn = self.turn.turn_number;
        self.auxiliary_tracking
            .uncontrolled_land_mana_permissions
            .iter()
            .any(|permission| permission.turn == current_turn)
    }

    /// Whether `player` holds a this-turn permission to tap lands they don't
    /// control for mana.
    pub fn has_uncontrolled_land_mana_permission(&self, player: PlayerId) -> bool {
        let current_turn = self.turn.turn_number;
        self.auxiliary_tracking
            .uncontrolled_land_mana_permissions
            .iter()
            .any(|permission| permission.player == player && permission.turn == current_turn)
    }

    /// Whether `player` may activate this mana ability of `source` only
    /// through the uncontrolled-land permission: `source` is a land another
    /// player controls and the ability has a {T} cost.
    pub fn may_tap_uncontrolled_land_for_mana(
        &self,
        player: PlayerId,
        source: ObjectId,
        ability: &crate::ability::ActivatedAbility,
    ) -> bool {
        self.has_uncontrolled_land_mana_permission(player)
            && ability.has_tap_cost()
            && self.controller_of_id(source).is_some_and(|controller| controller != player)
            && self.object_has_card_type(source, crate::types::CardType::Land)
    }

    /// The spending restrictions on mana `player` produces by tapping a land
    /// they don't control. With several permissions the player uses the least
    /// restrictive one (an unrestricted permission wins).
    pub(crate) fn uncontrolled_land_mana_restrictions(
        &self,
        player: PlayerId,
    ) -> Vec<crate::ability::ManaUsageRestriction> {
        let current_turn = self.turn.turn_number;
        let mut active = self
            .auxiliary_tracking
            .uncontrolled_land_mana_permissions
            .iter()
            .filter(|permission| permission.player == player && permission.turn == current_turn);
        let Some(first) = active.next() else {
            return Vec::new();
        };
        if first.mana_usage_restrictions.is_empty() {
            return Vec::new();
        }
        let mut restrictions = first.mana_usage_restrictions.clone();
        for permission in active {
            if permission.mana_usage_restrictions.is_empty() {
                return Vec::new();
            }
            if permission.mana_usage_restrictions.len() < restrictions.len() {
                restrictions = permission.mana_usage_restrictions.clone();
            }
        }
        restrictions
    }

    pub fn cleanup_vote_control_end_of_turn(&mut self) {
        let current_turn = self.turn.turn_number;
        self.auxiliary_tracking_mut()
            .vote_control_effects
            .retain(|(_, turn)| *turn != current_turn);
    }

    pub fn cleanup_combat_choice_control_end_of_turn(&mut self) {
        let current_turn = self.turn.turn_number;
        self.auxiliary_tracking_mut()
            .combat_choice_control_effects
            .retain(|effect| effect.expires_on_turn != current_turn);
    }

    pub(super) fn clear_player_control_from_source(&mut self, stable_id: StableId) {
        self.auxiliary_tracking_mut()
            .player_control_effects
            .retain(|effect| {
                !(matches!(effect.duration, PlayerControlDuration::UntilSourceLeaves)
                    && effect.source == Some(stable_id))
            });
    }

    fn is_source_on_battlefield(&self, stable_id: StableId) -> bool {
        self.find_object_by_stable_id(stable_id)
            .and_then(|id| self.object(id))
            .is_some_and(|obj| obj.zone == Zone::Battlefield)
    }

    /// Empty pools at a step/phase boundary without manufacturing a player's
    /// choice. Interactive owners use `empty_mana_pools_with_dm` instead.
    pub fn empty_mana_pools(&mut self) -> Result<(), crate::effects::ExecutionError> {
        crate::turn_runner::empty_mana_pools_without_choices(self)
    }

    pub(crate) fn mana_pools_and_provenance_empty(&self) -> bool {
        self.players.iter().all(|player| {
            !player.has_runtime_mana_provenance()
                && crate::events::mana::POOL_SYMBOLS
                    .iter()
                    .all(|symbol| player.mana_pool.amount(*symbol) == 0)
        })
    }

    pub fn empty_mana_pools_with_dm(
        &mut self,
        dm: &mut dyn crate::decision::DecisionMaker,
    ) -> Result<(), crate::effects::ExecutionError> {
        if self.mana_pools_and_provenance_empty() {
            return Ok(());
        }
        let checkpoint = self.clone();
        let players = self
            .players
            .iter()
            .filter(|player| player.is_in_game())
            .map(|player| player.id)
            .collect();
        let provenance = self
            .provenance_graph_mut()
            .alloc_root_event(crate::events::EventKind::ManaLost);
        let mut ctx = crate::effects::ExecutionContext::new(
            ObjectId::from_raw(0),
            self.turn.active_player,
            dm,
        )
        .with_cause(crate::events::cause::EventCause::from_game_rule())
        .with_provenance(provenance);
        let result =
            crate::effects::mana::mana_loss::execute_mana_losses(self, &mut ctx, players, true);
        let pending = ctx.decision_maker.awaiting_choice();
        if pending || result.is_err() {
            self.restore_execution_checkpoint(checkpoint, pending && result.is_ok());
        }
        if pending {
            return result.map(|_| ());
        }
        let mut outcome = result?;
        crate::effects::retain_unmatched_outcome_events(self, &mut outcome.events);
        for event in outcome.events {
            self.queue_trigger_event(event.provenance(), event);
        }
        Ok(())
    }

    /// Clears turn-scoped activated ability tracking.
    /// Called at the beginning of each turn.
    pub fn clear_activated_abilities_tracking(&mut self) {
        self.turn_store
            .turn_history
            .activated_abilities_this_turn
            .clear();
        self.turn_store
            .turn_history
            .loyalty_abilities_activated_this_turn
            .clear();
    }

    /// Record that a creature has attacked this turn.
    pub fn mark_creature_attacked_this_turn(&mut self, creature: ObjectId) {
        self.turn_store
            .turn_history
            .creatures_attacked_this_turn
            .insert(creature);
        if let Some(controller) = self.current_controller(creature) {
            self.turn_store
                .turn_history
                .creatures_attacked_by_player_this_turn
                .entry(controller)
                .or_default()
                .insert(creature);
        }
        let tally = self
            .turn_store
            .turn_history
            .creature_attack_counts_this_turn
            .entry(creature)
            .or_insert(0);
        *tally = tally.saturating_add(1);
        self.mark_continuous_state_dirty();
    }

    /// Check whether a creature has attacked this turn.
    pub fn creature_attacked_this_turn(&self, creature: ObjectId) -> bool {
        self.turn_store
            .turn_history
            .creatures_attacked_this_turn
            .contains(&creature)
    }

    /// Check whether a creature attacked a Battle this turn.
    pub fn creature_attacked_battle_this_turn(&self, creature: ObjectId) -> bool {
        self.turn_store
            .turn_history
            .creatures_attacked_battles_this_turn
            .contains(&creature)
    }

    /// Count how many times a creature has attacked this turn.
    pub fn creature_attack_count_this_turn(&self, creature: ObjectId) -> u32 {
        self.turn_store
            .turn_history
            .creature_attack_counts_this_turn
            .get(&creature)
            .copied()
            .unwrap_or(0)
    }

    /// Record an explicit combat damage assignment for the next combat damage step.
    pub fn set_combat_damage_assignment(
        &mut self,
        attacker: ObjectId,
        recipient: ObjectId,
        amount: u32,
    ) {
        self.turn_store
            .combat_damage_player_assignments
            .remove(&attacker);
        self.turn_store
            .combat_damage_assignments
            .entry(attacker)
            .or_default()
            .insert(recipient, amount);
    }

    /// Return the player entitled to choose `source`'s combat-damage division.
    pub fn combat_damage_assignment_player(&self, source: ObjectId) -> Option<PlayerId> {
        let combat = self.combat.as_ref()?;
        crate::combat_state::combat_damage_assignment_player(self, combat, source)
    }

    /// Record an assignment only when it was submitted by the rules-defined chooser.
    pub fn set_combat_damage_assignment_for_player(
        &mut self,
        assigning_player: PlayerId,
        source: ObjectId,
        recipient: ObjectId,
        amount: u32,
    ) -> Result<(), String> {
        let expected = self
            .combat_damage_assignment_player(source)
            .ok_or_else(|| format!("object {} is not assigning combat damage", source.0))?;
        if assigning_player != expected {
            return Err(format!(
                "player {} cannot assign combat damage for object {}; player {} chooses",
                assigning_player.0, source.0, expected.0
            ));
        }
        self.set_combat_damage_assignment(source, recipient, amount);
        Ok(())
    }

    /// Consume explicit damage assignments for an attacker.
    pub fn take_combat_damage_assignments(&mut self, attacker: ObjectId) -> HashMap<ObjectId, u32> {
        self.turn_store
            .combat_damage_player_assignments
            .remove(&attacker);
        self.turn_store
            .combat_damage_assignments
            .remove(&attacker)
            .unwrap_or_default()
    }

    /// Suppress an object's combat-damage assignment for the requested duration.
    pub fn suppress_combat_damage_assignment(
        &mut self,
        source: ObjectId,
        until: crate::effect::Until,
    ) {
        match until {
            crate::effect::Until::EndOfTurn => {
                self.turn_store.no_combat_damage_this_turn.insert(source);
            }
            crate::effect::Until::EndOfCombat => {
                self.turn_store.no_combat_damage_this_combat.insert(source);
            }
            _ => debug_assert!(false, "unsupported assignment suppression duration"),
        }
    }

    /// Whether this object currently assigns no combat damage.
    pub fn combat_damage_assignment_is_suppressed(&self, source: ObjectId) -> bool {
        self.turn_store.no_combat_damage_this_turn.contains(&source)
            || self
                .turn_store
                .no_combat_damage_this_combat
                .contains(&source)
    }

    /// Check whether an object performed a specific keyword action this turn.
    pub fn object_performed_keyword_action_this_turn(
        &self,
        object_id: ObjectId,
        action: KeywordActionKind,
    ) -> bool {
        let stable_id = self
            .object(object_id)
            .map(|object| object.stable_id.object_id())
            .unwrap_or(object_id);

        self.turn_store
            .turn_history
            .event_records
            .iter()
            .chain(self.turn_store.turn_history.staged_event_records.iter())
            .filter_map(|record| record.event.downcast::<crate::events::KeywordActionEvent>())
            .any(|event| {
                event.action == action && (event.source == object_id || event.source == stable_id)
            })
    }

    /// Check whether an object was exerted this turn.
    pub fn object_exerted_this_turn(&self, object_id: ObjectId) -> bool {
        self.object_performed_keyword_action_this_turn(object_id, KeywordActionKind::Exert)
    }

    pub fn creature_was_blocked_this_turn(&self, creature: ObjectId) -> bool {
        self.turn_store
            .turn_history
            .creature_was_blocked_this_turn(creature)
    }

    pub fn creature_blocked_this_turn(&self, creature: ObjectId) -> bool {
        self.turn_store
            .turn_history
            .creature_blocked_this_turn(creature)
    }

    pub fn creature_was_blocked_by_this_turn(&self, attacker: ObjectId, blocker: ObjectId) -> bool {
        self.turn_store
            .turn_history
            .creature_was_blocked_by_this_turn(attacker, blocker)
    }

    /// Record that a specific trigger fired this turn.
    pub fn record_trigger_fired(
        &mut self,
        source_object_id: ObjectId,
        trigger_id: TriggerIdentity,
    ) {
        let tally = self.turn_store.triggers_fired_per_object.entry((source_object_id, trigger_id)).or_default();
        *tally = tally.saturating_add(1);
        let tally = self
            .turn_store
            .turn_history
            .triggers_fired_this_turn
            .entry((source_object_id, trigger_id))
            .or_insert(0);
        *tally = tally.saturating_add(1);
        self.turn_store
            .turn_history
            .turn_counters
            .increment_trigger_identity(trigger_id);
    }

    /// Get how many times this trigger fired this turn.
    pub fn trigger_fire_count_this_turn(
        &self,
        source_object_id: ObjectId,
        trigger_id: TriggerIdentity,
    ) -> u32 {
        self.turn_store
            .turn_history
            .triggers_fired_this_turn
            .get(&(source_object_id, trigger_id))
            .copied()
            .unwrap_or(0)
    }

    pub fn trigger_fire_count_per_object(&self, source: ObjectId, identity: TriggerIdentity) -> u32 {
        self.turn_store.triggers_fired_per_object.get(&(source, identity)).copied().unwrap_or(0)
    }

    /// Record that a triggered ability's "Do this only once each turn"
    /// instruction was performed.
    pub fn record_do_this_action(
        &mut self,
        source_object_id: ObjectId,
        trigger_id: TriggerIdentity,
    ) {
        let tally = self
            .turn_store
            .turn_history
            .do_this_actions_this_turn
            .entry((source_object_id, trigger_id))
            .or_insert(0);
        *tally = tally.saturating_add(1);
    }

    /// Withdraw one recorded performance of a limited instruction that was
    /// accepted but could not be carried out (CR 603.2h).
    pub fn unrecord_do_this_action(
        &mut self,
        source_object_id: ObjectId,
        trigger_id: TriggerIdentity,
    ) {
        let key = (source_object_id, trigger_id);
        let history = &mut self.turn_store.turn_history.do_this_actions_this_turn;
        match history.get(&key).copied() {
            Some(count) if count > 1 => {
                history.insert(key, count - 1);
            }
            Some(_) => {
                history.remove(&key);
            }
            None => {}
        }
    }

    /// How many times a triggered ability's limited instruction was performed this turn.
    pub fn do_this_action_count_this_turn(
        &self,
        source_object_id: ObjectId,
        trigger_id: TriggerIdentity,
    ) -> u32 {
        self.turn_store
            .turn_history
            .do_this_actions_this_turn
            .get(&(source_object_id, trigger_id))
            .copied()
            .unwrap_or(0)
    }

    /// Record that a specific triggered ability resolved this turn.
    pub fn record_triggered_ability_resolved(
        &mut self,
        source_object_id: ObjectId,
        trigger_id: TriggerIdentity,
    ) {
        let tally = self
            .turn_store
            .turn_history
            .triggered_abilities_resolved_this_turn
            .entry((source_object_id, trigger_id))
            .or_insert(0);
        *tally = tally.saturating_add(1);
        self.turn_store.turn_history.turn_counters.increment_named(
            triggered_ability_resolution_turn_counter_name(source_object_id, trigger_id),
        );
    }

    /// Get how many times this triggered ability resolved this turn.
    pub fn triggered_ability_resolution_count_this_turn(
        &self,
        source_object_id: ObjectId,
        trigger_id: TriggerIdentity,
    ) -> u32 {
        self.turn_store
            .turn_history
            .triggered_abilities_resolved_this_turn
            .get(&(source_object_id, trigger_id))
            .copied()
            .unwrap_or_else(|| {
                self.named_turn_counter(&triggered_ability_resolution_turn_counter_name(
                    source_object_id,
                    trigger_id,
                ))
            })
    }

    /// Record an event kind occurrence this turn.
    pub fn record_trigger_event_kind(&mut self, event_kind: EventKind) {
        self.turn_store
            .turn_history
            .turn_counters
            .increment_event_kind(event_kind);
    }

    /// Get event kind occurrence count this turn.
    pub fn trigger_event_kind_count_this_turn(&self, event_kind: EventKind) -> u32 {
        self.turn_store
            .turn_history
            .turn_counters
            .get(&TurnCounterKey::EventKind(event_kind))
    }

    /// Record the attack target captured while paying a Ninjutsu cost.
    pub fn record_ninjutsu_attack_target(
        &mut self,
        source: ObjectId,
        target: crate::combat_state::AttackTarget,
    ) {
        self.combat_transients_mut()
            .ninjutsu_attack_targets
            .entry(source)
            .or_default()
            .push(target);
    }

    /// Return the most recent Ninjutsu attack target for a source without consuming it.
    pub fn last_ninjutsu_attack_target(
        &self,
        source: ObjectId,
    ) -> Option<&crate::combat_state::AttackTarget> {
        self.combat_transients
            .ninjutsu_attack_targets
            .get(&source)
            .and_then(|targets| targets.last())
    }

    /// Consume the most recent Ninjutsu attack target for a source.
    pub fn pop_ninjutsu_attack_target(
        &mut self,
        source: ObjectId,
    ) -> Option<crate::combat_state::AttackTarget> {
        let transients = self.combat_transients_mut();
        let (popped, remove_entry) = {
            let targets = transients.ninjutsu_attack_targets.get_mut(&source)?;
            let popped = targets.pop();
            (popped, targets.is_empty())
        };
        if remove_entry {
            transients.ninjutsu_attack_targets.remove(&source);
        }
        popped
    }

    /// Forget any pending Ninjutsu attack targets for a source.
    pub fn clear_ninjutsu_attack_targets_for(&mut self, source: ObjectId) {
        self.combat_transients_mut()
            .ninjutsu_attack_targets
            .remove(&source);
    }

    /// Record the attack target captured while paying a Sneak cost.
    pub fn record_sneak_attack_target(
        &mut self,
        source: ObjectId,
        target: crate::combat_state::AttackTarget,
    ) {
        self.combat_transients_mut()
            .sneak_attack_targets
            .entry(source)
            .or_default()
            .push(target);
    }

    /// Return the most recent Sneak attack target for a source without consuming it.
    pub fn last_sneak_attack_target(
        &self,
        source: ObjectId,
    ) -> Option<&crate::combat_state::AttackTarget> {
        self.combat_transients
            .sneak_attack_targets
            .get(&source)
            .and_then(|targets| targets.last())
    }

    /// Consume the most recent Sneak attack target for a source.
    pub fn pop_sneak_attack_target(
        &mut self,
        source: ObjectId,
    ) -> Option<crate::combat_state::AttackTarget> {
        let transients = self.combat_transients_mut();
        let (popped, remove_entry) = {
            let targets = transients.sneak_attack_targets.get_mut(&source)?;
            let popped = targets.pop();
            (popped, targets.is_empty())
        };
        if remove_entry {
            transients.sneak_attack_targets.remove(&source);
        }
        popped
    }

    /// Forget any pending Sneak attack targets for a source.
    pub fn clear_sneak_attack_targets_for(&mut self, source: ObjectId) {
        self.combat_transients_mut()
            .sneak_attack_targets
            .remove(&source);
    }

    /// Clear combat-damage player hits tracked for the current trigger batch.
    pub fn clear_combat_damage_player_batch_hits(&mut self) {
        self.combat_transients_mut()
            .combat_damage_player_batch_hits
            .clear();
    }

    /// Record a combat-damage player hit for the current trigger batch.
    pub fn record_combat_damage_player_batch_hit(&mut self, source: ObjectId, player: PlayerId) {
        self.combat_transients_mut()
            .combat_damage_player_batch_hits
            .push((source, player));
    }

    /// Return combat-damage player hits already seen in the current trigger batch.
    pub fn combat_damage_player_batch_hits(&self) -> &[(ObjectId, PlayerId)] {
        &self.combat_transients.combat_damage_player_batch_hits
    }

    /// Clear combat-damage object hits tracked for the current trigger batch.
    pub fn clear_combat_damage_object_batch_hits(&mut self) {
        self.combat_transients_mut()
            .combat_damage_object_batch_hits
            .clear();
    }

    /// Record a combat-damage object hit for the current trigger batch.
    pub fn record_combat_damage_object_batch_hit(&mut self, source: ObjectId, object: ObjectId) {
        self.combat_transients_mut()
            .combat_damage_object_batch_hits
            .push((source, object));
    }

    /// Return combat-damage object hits already seen in the current trigger batch.
    pub fn combat_damage_object_batch_hits(&self) -> &[(ObjectId, ObjectId)] {
        &self.combat_transients.combat_damage_object_batch_hits
    }

    fn ability_mana_production_counter_key(
        source: ObjectId, player: PlayerId, ability_index: Option<usize>,
        trigger_identity: Option<TriggerIdentity>,
    ) -> Option<String> {
        let identity = if let Some(index) = ability_index {
            format!("activated:{index}")
        } else if let Some(identity) = trigger_identity {
            format!("triggered:{}", identity.0)
        } else { return None; };
        Some(format!("ability_mana_production:{}:{}:{identity}", source.0, player.0))
    }

    pub(crate) fn record_ability_mana_production(
        &mut self, source: ObjectId, player: PlayerId, ability_index: Option<usize>,
        trigger_identity: Option<TriggerIdentity>,
    ) {
        if let Some(key) = Self::ability_mana_production_counter_key(source, player, ability_index, trigger_identity) {
            self.increment_named_turn_counter(key);
        }
    }

    pub(crate) fn ability_mana_production_count_this_turn(
        &self, source: ObjectId, player: PlayerId, ability_index: Option<usize>,
        trigger_identity: Option<TriggerIdentity>,
    ) -> u32 {
        Self::ability_mana_production_counter_key(source, player, ability_index, trigger_identity)
            .map_or(0, |key| self.named_turn_counter(&key))
    }

    /// Increment an arbitrary named turn counter.
    pub fn increment_named_turn_counter(&mut self, name: impl Into<String>) {
        self.turn_store
            .turn_history
            .turn_counters
            .increment_named(name);
    }

    /// Get an arbitrary named turn counter value.
    pub fn named_turn_counter(&self, name: &str) -> u32 {
        self.turn_store
            .turn_history
            .turn_counters
            .get(&TurnCounterKey::Named(name.to_string()))
    }

    // A grouped ability whose origin is missing must be refused. Keep
    // that case distinct from abilities without a group in a single read.
    fn checked_activation_group(
        &self, source: ObjectId, ability_index: usize,
    ) -> Result<Option<ActivationGroupReceipt>, ()> {
        let Some(chars) = self.current_characteristics_shared(source) else { return Ok(None) };
        let Some(ability) = chars.abilities.get(ability_index) else { return Ok(None) };
        let crate::ability::AbilityKind::Activated(activated) = &ability.kind else { return Ok(None) };
        let Some(ironsmith_core::ActivatedAbilityKeyword::Grouped { family, group, step, rule }) = activated.keyword else {
            return Ok(None);
        };
        let acquisition = chars.abilities.origin(ability_index).ok_or(())?.acquisition_origin();
        Ok(Some(ActivationGroupReceipt { family, source, acquisition, group, step, rule }))
    }

    pub(crate) fn activation_group_receipt(&self, source: ObjectId, ability_index: usize) -> Option<ActivationGroupReceipt> {
        self.checked_activation_group(source, ability_index).ok().flatten()
    }

    pub(crate) fn activation_group_allows(&self, source: ObjectId, ability_index: usize) -> bool {
        let receipt = match self.checked_activation_group(source, ability_index) {
            Ok(Some(receipt)) => receipt,
            Ok(None) => return true,
            Err(()) => return false,
        };
        let history = &self.turn_store.activation_group_receipts;
        if history.contains(&receipt) { return false; }
        match receipt.rule {
            ironsmith_core::ActivationGroupRule::Once => true,
            ironsmith_core::ActivationGroupRule::Sequential => {
                let previous = history.iter().filter(|other| other.source == source
                    && other.family == receipt.family && other.group == receipt.group
                    && other.acquisition == receipt.acquisition && other.rule == receipt.rule
                    && other.step < receipt.step).count();
                previous >= receipt.step as usize && (0..receipt.step).all(|step|
                    history.contains(&ActivationGroupReceipt { step, ..receipt.clone() }))
            },
            ironsmith_core::ActivationGroupRule::Exclusive => !history.iter().any(|other|
                other.source == source && other.family == receipt.family && other.rule == ironsmith_core::ActivationGroupRule::Exclusive),
        }
    }

    pub(crate) fn announce_exhaust_activation(
        &mut self,
        source: ObjectId,
        ability_index: usize,
    ) -> Option<ExhaustActivationAnnouncement> {
        let chars = self.current_characteristics_shared(source)?;
        let crate::ability::AbilityKind::Activated(activated) = &chars.abilities.get(ability_index)?.kind else { return None };
        if !activated.is_exhaust_ability()
            && !matches!(activated.keyword, Some(ironsmith_core::ActivatedAbilityKeyword::Grouped { .. }))
        {
            return None;
        }
        let origin = chars.abilities.origin(ability_index).cloned();
        let definition = activated.effects.activation_definition;
        let origin_before = origin.as_ref().and_then(|origin| {
            self.turn_store
                .ability_activations_per_object
                .get(&(source, origin.clone()))
                .copied()
        });
        let mut keys = vec![TurnCounterKey::Named(self.activated_ability_turn_counter_name(
            source,
            ability_index,
        ))];
        if let Some(controller) = self.object(source).map(|object| self.controller_of(object)) {
            keys.push(TurnCounterKey::Named(exhaust_ability_turn_counter_name(
                controller,
            )));
        }
        let counters: Vec<_> = keys
            .into_iter()
            .map(|key| {
                let before = self
                    .turn_store
                    .turn_history
                    .turn_counters
                    .counters
                    .get(&key)
                    .copied();
                (key, before)
            })
            .collect();
        let was_activated = self
            .turn_store
            .turn_history
            .activated_abilities_this_turn
            .contains(&(source, ability_index));
        let was_exhausted = self
            .turn_store
            .exhaust_abilities_activated
            .contains(&(source, ability_index));
        let was_in_progress = self
            .turn_store
            .exhaust_activations_in_progress
            .contains(&(source, ability_index));
        let group_receipt = self.activation_group_receipt(source, ability_index)
            .map(|receipt| { let existed = self.turn_store.activation_group_receipts.contains(&receipt); (receipt, existed) });
        self.begin_exhaust_activation(source, ability_index);
        let origin = origin.map(|origin| {
            let after = self
                .turn_store
                .ability_activations_per_object
                .get(&(source, origin.clone()))
                .copied()
                .unwrap_or(0);
            (
                origin,
                origin_before,
                after.saturating_sub(origin_before.unwrap_or(0)),
            )
        });
        let counters = counters
            .into_iter()
            .map(|(key, before)| {
                let added = self
                    .turn_store
                    .turn_history
                    .turn_counters
                    .get(&key)
                    .saturating_sub(before.unwrap_or(0));
                (key, before, added)
            })
            .collect();
        Some(ExhaustActivationAnnouncement {
            source,
            ability_index,
            origin,
            definition,
            counters,
            was_activated,
            was_exhausted,
            was_in_progress,
            group_receipt,
        })
    }

    pub(crate) fn cancel_exhaust_announcement(
        &mut self,
        announcement: ExhaustActivationAnnouncement,
    ) {
        let ExhaustActivationAnnouncement {
            source,
            ability_index,
            origin,
            definition,
            counters,
            was_activated,
            was_exhausted,
            was_in_progress,
            group_receipt,
        } = announcement;
        if let Some((receipt, false)) = group_receipt { self.turn_store.activation_group_receipts.remove(&receipt); }
        if let Some((origin, before, added)) = origin {
            let key = (source, origin);
            let turn_key = (source, key.1.clone(), definition);
            if let Some(counts) = self.turn_store.turn_history.ability_activation_counts.as_mut()
                && let Some(current) = counts.get_mut(&turn_key)
            {
                *current = current.saturating_sub(added);
                if *current == 0 { counts.remove(&turn_key); }
            }
            if let Some(current) = self
                .turn_store
                .ability_activations_per_object
                .get(&key)
                .copied()
            {
                let remaining = current.saturating_sub(added);
                if remaining == 0 && before.is_none() {
                    self.turn_store.ability_activations_per_object.remove(&key);
                } else {
                    self.turn_store
                        .ability_activations_per_object
                        .insert(key, remaining);
                }
            }
        }
        for (key, before, added) in counters {
            let tracker = &mut self.turn_store.turn_history.turn_counters;
            if let Some(current) = tracker.counters.get(&key).copied() {
                let remaining = current.saturating_sub(added);
                if remaining == 0 && before.is_none() {
                    tracker.counters.remove(&key);
                } else {
                    tracker.counters.insert(key, remaining);
                }
            }
        }
        if self.ability_activation_count_this_turn(source, ability_index) == 0 {
            if !was_activated {
                self.turn_store
                    .turn_history
                    .activated_abilities_this_turn
                    .remove(&(source, ability_index));
            }
            if !was_exhausted {
                self.turn_store
                    .exhaust_abilities_activated
                    .remove(&(source, ability_index));
            }
        }
        if !was_in_progress {
            self.turn_store
                .exhaust_activations_in_progress
                .remove(&(source, ability_index));
        }
    }

    /// CR 702.177b counts beginning an Exhaust activation, including while
    /// paying for it. Action checkpoints roll this fact back on cancellation.
    pub(crate) fn begin_exhaust_activation(&mut self, source: ObjectId, ability_index: usize) {
        if self
            .current_characteristics_shared(source)
            .as_ref().and_then(|chars| chars.abilities.get(ability_index))
            .is_some_and(|ability| {
                matches!(&ability.kind, crate::ability::AbilityKind::Activated(activated)
                if activated.is_exhaust_ability() || matches!(activated.keyword, Some(ironsmith_core::ActivatedAbilityKeyword::Grouped { .. })))
            })
        {
            self.record_ability_activation_legacy(source, ability_index, false);
            self.turn_store
                .exhaust_activations_in_progress
                .insert((source, ability_index));
        }
    }

    /// Records that an activated ability was used.
    /// Used for OncePerTurn timing restrictions.
    pub fn record_ability_activation(&mut self, source: ObjectId, ability_index: usize) {
        self.record_ability_activation_legacy(source, ability_index, true);
    }

    fn record_ability_activation_legacy(&mut self, source: ObjectId, ability_index: usize, committed_without_evidence: bool) {
        let chars = self.current_characteristics_shared(source);
        let origin = chars.as_ref().and_then(|v| v.abilities.origin(ability_index).cloned());
        let definition = chars.as_ref().and_then(|v| v.abilities.get(ability_index))
            .and_then(|ability| match &ability.kind {
                crate::ability::AbilityKind::Activated(ability) => ability.effects.activation_definition,
                _ => None,
            });
        if committed_without_evidence && let Some(origin) = &origin {
            self.turn_store.activation_mana_colors.insert((source, origin.clone(), definition), None);
        }
        self.record_ability_activation_with_origin(source, ability_index, origin, definition);
    }

    pub(crate) fn unused_activation_mana_colors(
        &self, source: ObjectId, origin: Option<&crate::continuous::AbilityOrigin>,
        definition: Option<ironsmith_core::LinkedExileDefinition>,
    ) -> crate::color::ColorSet {
        let Some(origin) = origin else { return crate::color::ColorSet::COLORLESS; };
        let spent = match self.turn_store.activation_mana_colors.get(&(source, origin.clone(), definition)) {
            None => crate::color::ColorSet::COLORLESS,
            Some(Some(spent)) => *spent,
            Some(None) => return crate::color::ColorSet::COLORLESS,
        };
        crate::color::Color::ALL.into_iter().filter(|color| !spent.contains(*color))
            .fold(crate::color::ColorSet::COLORLESS, |set, color| set.union(crate::color::ColorSet::from_color(color)))
    }

    /// Commit history together with the activation, after complete payment and
    /// before its effects execute. Mana-as-any-color never changes unit.symbol.
    pub(crate) fn record_ability_activation_with_payment(
        &mut self, source: ObjectId, ability_index: usize, activator: PlayerId,
        origin: Option<crate::continuous::AbilityOrigin>,
        definition: Option<ironsmith_core::LinkedExileDefinition>,
        evidence: Option<&crate::events::mana::ManaSpendEvidence>,
    ) {
        if let Some(origin) = &origin {
            if let Some(definition) = definition {
                let count = self.turn_store.ability_activations_by_actor
                    .entry((source, origin.clone(), definition, activator)).or_default();
                *count = count.saturating_add(1);
                self.bump_mutation_revision();
                self.mark_continuous_state_dirty();
            }
            let observed = evidence.map(|evidence| evidence.units.iter().filter_map(|unit|unit.symbol.unit_color())
                .fold(crate::color::ColorSet::COLORLESS, |set,color|set.union(crate::color::ColorSet::from_color(color))));
            let key = (source, origin.clone(), definition);
            let previous = self.turn_store.activation_mana_colors.get(&key).copied();
            let combined = match (previous, observed) {
                (None, colors) => colors,
                (Some(Some(before)), Some(now)) => Some(before.union(now)),
                _ => None,
            };
            self.turn_store.activation_mana_colors.insert(key, combined);
        }
        self.record_ability_activation_with_origin(source, ability_index, origin, definition);
    }

    pub(crate) fn record_ability_activation_with_origin(
        &mut self,
        source: ObjectId,
        ability_index: usize,
        origin: Option<crate::continuous::AbilityOrigin>,
        definition: Option<ironsmith_core::LinkedExileDefinition>,
    ) {
        if self
            .turn_store
            .exhaust_activations_in_progress
            .remove(&(source, ability_index))
            .is_some()
        {
            return;
        }
        if let Some(receipt) = self.activation_group_receipt(source, ability_index) {
            self.turn_store.activation_group_receipts.insert(receipt);
        }
        if let Some(origin) = origin {
            if let Some(counts) = self.turn_store.turn_history.ability_activation_counts.as_mut() {
                let turn_total = counts.entry((source, origin.clone(), definition)).or_default();
                *turn_total = turn_total.saturating_add(1);
            }
            let total = self
                .turn_store
                .ability_activations_per_object
                .entry((source, origin))
                .or_default();
            *total = total.saturating_add(1);
        } else {
            // A legacy admission without an acquisition is not a known zero.
            self.turn_store.turn_history.ability_activation_counts = None;
        }
        let exhaust_controller = self
            .current_characteristics_shared(source)
            .as_ref().and_then(|chars| chars.abilities.get(ability_index))
            .filter(|ability| {
                matches!(&ability.kind,
                crate::ability::AbilityKind::Activated(activated) if activated.is_exhaust_ability())
            })
            .and_then(|_| self.object(source).map(|object| self.controller_of(object)));
        self.turn_store
            .turn_history
            .activated_abilities_this_turn
            .insert((source, ability_index));
        let key = self.activated_ability_turn_counter_name(source, ability_index);
        self.turn_store.turn_history.turn_counters.increment_named(key);
        if let Some(controller) = exhaust_controller {
            self.turn_store
                .exhaust_abilities_activated
                .insert((source, ability_index));
            self.turn_store
                .turn_history
                .turn_counters
                .increment_named(exhaust_ability_turn_counter_name(controller));
        }
    }

    /// Check if an activated ability has been used this turn.
    pub fn ability_activated_this_turn(&self, source: ObjectId, ability_index: usize) -> bool {
        self.ability_activation_count_this_turn(source, ability_index) != 0
    }

    /// Get how many times an activated ability has been used this turn.
    pub fn ability_activation_count_this_turn(
        &self,
        source: ObjectId,
        ability_index: usize,
    ) -> u32 {
        // A fresh copy effect confers new instances even if the same
        // permanent copies the same card again (CR 602.5). A display slot
        // can also move when another ability is removed.
        if let Some(counts) = &self.turn_store.turn_history.ability_activation_counts
            && !counts.is_empty()
            && let Some(chars) = self.current_characteristics_shared(source)
            && let Some(origin @ (crate::continuous::AbilityOrigin::Effect { .. }
                | crate::continuous::AbilityOrigin::Borrowed { .. })) = chars.abilities.origin(ability_index)
            && let Some(ability) = chars.abilities.get(ability_index)
            && let crate::ability::AbilityKind::Activated(activated) = &ability.kind
        {
            return counts.get(&(source, origin.clone(), activated.effects.activation_definition))
                .copied().unwrap_or(0);
        }
        self.named_turn_counter(&self.activated_ability_turn_counter_name(source, ability_index))
    }

    /// Records that a loyalty ability of this permanent was activated this turn.
    pub fn record_loyalty_ability_activation(&mut self, source: ObjectId) {
        self.turn_store
            .turn_history
            .loyalty_abilities_activated_this_turn
            .insert(source);
        self.increment_named_turn_counter(
            crate::effects::player::loyalty_activation_allowance::loyalty_activation_counter(
                source,
            ),
        );
    }

    /// How many loyalty abilities of this permanent were activated this turn.
    pub fn loyalty_activations_this_turn(&self, source: ObjectId) -> u32 {
        let counted = self.named_turn_counter(
            &crate::effects::player::loyalty_activation_allowance::loyalty_activation_counter(
                source,
            ),
        );
        counted.max(u32::from(self.loyalty_ability_activated_this_turn(source)))
    }

    /// Check if any loyalty ability of this permanent has been activated this turn.
    pub fn loyalty_ability_activated_this_turn(&self, source: ObjectId) -> bool {
        self.turn_store
            .turn_history
            .loyalty_abilities_activated_this_turn
            .contains(&source)
    }

    /// Check if an exhaust ability has already been activated by this object instance.
    pub fn exhaust_ability_activated(&self, source: ObjectId, ability_index: usize) -> bool {
        if let Some(origin) = self
            .current_characteristics(source)
            .and_then(|chars| chars.abilities.origin(ability_index).cloned())
        {
            return self
                .turn_store
                .ability_activations_per_object
                .get(&(source, origin))
                .copied()
                .unwrap_or(0)
                > 0;
        }
        self.turn_store
            .exhaust_abilities_activated
            .contains(&(source, ability_index))
    }

    /// Count exhaust activations by this player during the current turn.
    pub fn exhaust_ability_activation_count_this_turn(&self, player: PlayerId) -> u32 {
        self.named_turn_counter(&exhaust_ability_turn_counter_name(player))
    }

    /// Record that a specific activated ability resolved this turn.
    pub fn record_activated_ability_resolved(&mut self, source: ObjectId, ability_index: usize) {
        let tally = self
            .turn_store
            .turn_history
            .activated_abilities_resolved_this_turn
            .entry((source, ability_index))
            .or_insert(0);
        *tally = tally.saturating_add(1);
        self.turn_store.turn_history.turn_counters.increment_named(
            activated_ability_resolution_turn_counter_name(source, ability_index),
        );
    }

    /// Get how many times this activated ability resolved this turn.
    pub fn activated_ability_resolution_count_this_turn(
        &self,
        source: ObjectId,
        ability_index: usize,
    ) -> u32 {
        self.turn_store
            .turn_history
            .activated_abilities_resolved_this_turn
            .get(&(source, ability_index))
            .copied()
            .unwrap_or_else(|| {
                self.named_turn_counter(&activated_ability_resolution_turn_counter_name(
                    source,
                    ability_index,
                ))
            })
    }

    /// Record that a mode index was chosen for an activated modal ability.
    pub fn record_ability_mode_choice(
        &mut self,
        source: ObjectId,
        ability_index: usize,
        mode_index: usize,
        this_turn: bool,
    ) {
        if this_turn {
            self.turn_store
                .turn_history
                .chosen_modes_by_ability_this_turn
                .entry((source, ability_index))
                .or_default()
                .insert(mode_index);
        } else {
            self.choice_store_mut()
                .chosen_modes_by_ability
                .entry((source, ability_index))
                .or_default()
                .insert(mode_index);
        }
    }

    /// Check whether a given mode index has already been chosen for an activated ability.
    pub fn ability_mode_was_chosen(
        &self,
        source: ObjectId,
        ability_index: usize,
        mode_index: usize,
        this_turn: bool,
    ) -> bool {
        let target_map = if this_turn {
            &self
                .turn_store
                .turn_history
                .chosen_modes_by_ability_this_turn
        } else {
            &self.choice_store.chosen_modes_by_ability
        };
        target_map
            .get(&(source, ability_index))
            .is_some_and(|modes| modes.contains(&mode_index))
    }

    /// Check whether an activated modal ability still has an unchosen mode available.
    pub fn ability_has_unchosen_mode(
        &self,
        source: ObjectId,
        ability_index: usize,
        total_mode_count: usize,
        this_turn: bool,
    ) -> bool {
        if total_mode_count == 0 {
            return false;
        }
        let target_map = if this_turn {
            &self
                .turn_store
                .turn_history
                .chosen_modes_by_ability_this_turn
        } else {
            &self.choice_store.chosen_modes_by_ability
        };
        let chosen_count = target_map
            .get(&(source, ability_index))
            .map_or(0, HashSet::len);
        chosen_count < total_mode_count
    }

    /// Returns the rules-active player. The scheduler deliberately retains a
    /// departed player's id as the progression anchor for the rest of that
    /// turn, but CR 800.4j says the turn then has no active player.
    pub fn active_player_id(&self) -> Option<PlayerId> {
        self.player(self.turn.active_player)
            .filter(|player| player.is_in_game())
            .map(|player| player.id)
    }

    /// Returns the active player.
    pub fn active_player(&self) -> Option<&Player> {
        self.active_player_id().and_then(|id| self.player(id))
    }

    /// Returns a mutable reference to the active player.
    pub fn active_player_mut(&mut self) -> Option<&mut Player> {
        let id = self.active_player_id()?;
        self.player_mut(id)
    }

    /// Pushes a spell or ability onto the stack.
    pub fn push_to_stack(&mut self, entry: StackEntry) {
        self.try_push_to_stack(entry)
            .expect("adding a stack object requires successful continuous discovery");
    }

    pub fn try_push_to_stack(&mut self, mut entry: StackEntry)
        -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError>
    {
        let checkpoint = self.clone();
        if entry.is_ability && entry.linked_exile_owner.is_none() {
            entry.linked_exile_owner = crate::linked_exile::LinkedExileOwner::across_faces(self, &entry);
        }
        // Target-relative participant bindings are announcement facts. Store
        // them in the entry's existing retained-reference map so copies and
        // retargeting retain the same designated players for each slot.
        for assignment in &entry.target_assignments {
            if !matches!(assignment.spec.base(), crate::target::ChooseSpec::Object(filter)
                if filter.target_controller_fixed_on_announcement) { continue; }
            for index in assignment.range.clone() {
                let key = crate::tag::TagKey::from(format!("__announced_target_controller_{index}__"));
                if entry.tagged_objects.contains_key(&key) { continue; }
                if let Some(crate::game_state::Target::Object(id)) = entry.targets.get(index)
                    && let Some(object) = self.object(*id)
                    && let Some(snapshot) = crate::snapshot::ObjectSnapshot::capture_for_execution(object, self)
                { entry.tagged_objects.insert(key, vec![snapshot]); }
            }
        }
        if !entry.is_ability {
            self.stage_initial_controller_for_assembly(entry.object_id, entry.controller);
        }
        // Costs record their choice before this entry is constructed. Consume
        // it now so countering or copying another activation cannot change it.
        if entry.is_ability
            && entry.ninjutsu_attack_target.is_none()
            && entry.ability_effects.as_ref().is_some_and(|program| {
                program.all_effects().into_iter().any(|effect| {
                    effect
                        .downcast_ref::<crate::effects::NinjutsuEffect>()
                        .is_some()
                })
            })
        {
            entry.ninjutsu_attack_target = self.pop_ninjutsu_attack_target(entry.object_id);
        }
        if !entry.is_ability {
            let tag = crate::tag::TagKey::from(ironsmith_core::MANA_SOURCES_SPENT_TO_CAST_TAG);
            let spent_sources = self
                .object(entry.object_id)
                .and_then(|source| source.cast_tagged_objects.get(&tag))
                .filter(|snapshots| !snapshots.is_empty())
                .cloned();
            if let Some(spent_sources) = spent_sources {
                entry.tagged_objects.entry(tag).or_insert(spent_sources);
            }
        }
        if entry.source_snapshot.is_none()
            && let Some(source) = self.object(entry.object_id)
        {
            let Some(snapshot) = crate::snapshot::ObjectSnapshot::capture_for_execution(source, self) else {
                let error = crate::static_ability_processor::StaticEffectDiscoveryError::UnavailableCharacteristics {
                    object: entry.object_id,
                };
                self.restore_execution_checkpoint(checkpoint, false);
                return Err(error);
            };
            entry.source_stable_id.get_or_insert(snapshot.stable_id);
            entry
                .source_name
                .get_or_insert_with(|| snapshot.name.to_string());
            entry.source_snapshot = Some(snapshot);
        }
        if entry.is_ability && entry.ability_id.is_none() {
            entry.ability_id = Some(self.allocate_stack_ability_id());
        }
        // CR 400.7j: a spell's or ability's effects can find an object its
        // cost moved to a public zone. Costs are paid by now, so re-point the
        // tags they recorded at the objects the cards became; any later move
        // makes a new object the resolution can't follow (CR 400.7).
        if entry.triggering_event.is_none() {
            for (tag, snapshots) in entry.tagged_objects.iter_mut() {
                if (tag.as_str().starts_with("__additional_cost_tap:")||tag.as_str().starts_with("__additional_cost_tap_instance:"))
                    || tag.as_str() == crate::tag::SOURCE_COST_PUBLIC_ARRIVAL_TAG
                    || tag.as_str() == crate::tag::SOURCE_EMERGE_SACRIFICE_TAG
                    || matches!(ironsmith_core::tag::SacrificeCostTag::parse(tag), Some(ironsmith_core::tag::SacrificeCostTag::OriginalResult(_)))
                    || tag.as_str().starts_with("__paid_departure__")
                    || tag.as_str().starts_with("__pre_move_history__")
                {
                    continue;
                }
                for snapshot in snapshots.iter_mut() {
                    if let Some(current) = self.find_object_by_stable_id(snapshot.stable_id)
                        && current != snapshot.object_id
                        && self.object(snapshot.object_id).is_none()
                        && let Some(object) = self.object(current)
                        && object.zone.is_public()
                    {
                        snapshot.object_id = current;
                        snapshot.zone = object.zone;
                    }
                }
            }
        }
        // "Choose one that hasn't been chosen [this turn]": modes are chosen
        // as the ability is activated or put on the stack (CR 602.2b,
        // 603.3c), so that is when they become "chosen". Copies are made
        // without this path and choose nothing.
        if entry.is_ability
            && let (Some(modes), Some(program)) = (&entry.chosen_modes, &entry.ability_effects)
            && let Some((ability_index, this_turn)) =
                crate::effects::composition::previously_chosen_mode_restriction(
                    self,
                    entry.object_id,
                    program.all_effects(),
                )
        {
            for &mode_index in modes {
                self.record_ability_mode_choice(
                    entry.object_id,
                    ability_index,
                    mode_index,
                    this_turn,
                );
            }
        }
        self.record_grand_melee_stack_provenance(entry.provenance);
        let added = crate::events::spells::StackObjectAddedEvent::from_entry(&entry);
        let added_provenance = entry.provenance;
        self.stack.push(entry);
        self.queue_trigger_event(added_provenance,
            crate::triggers::TriggerEvent::new_with_provenance(added, added_provenance));
        // Stack filters inspect the entry, not just the object's zone. The
        // source snapshot above may have cached characteristics before this
        // entry existed. Invalidate before regenerating replacement abilities.
        self.bump_mutation_revision();
        // The push itself is observed as a stack change: it invalidates the
        // continuous state exactly when a retained derivation read the stack.
        // The announcement checkpoint above already owns rollback for
        // both the new entry and everything its refresh publishes.
        if let Err(error) = self.refresh_in_transaction() {
            self.restore_execution_checkpoint(checkpoint, false);
            return Err(error);
        }
        Ok(())
    }

    /// Reserve a fresh [`StackEntry::ability_id`].
    pub(crate) fn allocate_stack_ability_id(&mut self) -> ObjectId {
        let next = self
            .stack
            .iter()
            .filter_map(|entry| entry.ability_id)
            .map(|id| id.0 + 1)
            .max()
            .unwrap_or(0)
            .max(self.effect_store.next_stack_ability_id)
            .max(crate::game_state::STACK_ABILITY_ID_BASE);
        self.effect_store.next_stack_ability_id = next + 1;
        ObjectId::from_raw(next)
    }

    pub fn next_stack_ability_id_counter(&self) -> u64 {
        self.effect_store.next_stack_ability_id
    }

    pub fn set_next_stack_ability_id_counter(&mut self, next: u64) {
        self.effect_store.next_stack_ability_id =
            next.max(crate::game_state::STACK_ABILITY_ID_BASE);
    }

    /// The ability on the stack a target id names, if it names one by its
    /// [`StackEntry::ability_id`].
    pub fn stack_ability_entry(&self, id: ObjectId) -> Option<&StackEntry> {
        if id.0 < crate::game_state::STACK_ABILITY_ID_BASE {
            return None;
        }
        self.stack.iter().find(|entry| entry.ability_id == Some(id))
    }

    /// How a target id that names an ability on the stack reads to players:
    /// "<source> ability". Stack objects are public (CR 405.1).
    pub fn stack_ability_name(&self, id: ObjectId) -> Option<String> {
        let entry = self.stack_ability_entry(id)?;
        let source_name = self
            .object(entry.object_id)
            .map(|object| object.name.to_string())
            .or_else(|| entry.source_name.clone())
            .unwrap_or_else(|| "Ability".to_string());
        Some(format!("{source_name} ability"))
    }

    /// Stack index of the spell or ability a target id names: an ability by
    /// its own [`StackEntry::ability_id`], a spell by its object id.
    pub fn stack_entry_index_for_target(&self, id: ObjectId) -> Option<usize> {
        if id.0 >= crate::game_state::STACK_ABILITY_ID_BASE
            && let Some(index) = self
                .stack
                .iter()
                .position(|entry| entry.ability_id == Some(id))
        {
            return Some(index);
        }
        self.stack
            .iter()
            .position(|entry| entry.object_id == id && !entry.is_ability)
    }

    /// Re-snapshot a cast spell's last-known information after its stack entry
    /// changed (new targets), so an effect that later copies the spell after it
    /// left the stack uses the spell as it last existed there (CR 608.2h).
    pub fn refresh_cast_spell_lki_for_stack_index(&mut self, stack_idx: usize) {
        let Some(entry) = self.stack.get(stack_idx) else {
            return;
        };
        if entry.is_ability
            || !self
                .turn_store
                .cast_spell_lki
                .contains_key(&entry.object_id)
        {
            return;
        }
        let Some(object) = self.object(entry.object_id).cloned() else {
            return;
        };
        let entry = entry.clone();
        self.turn_store
            .cast_spell_lki
            .insert(entry.object_id, std::sync::Arc::new((object, entry)));
    }

    /// Keeps a resolving spell's entry readable after it was popped for
    /// resolution: the spell is still on the stack until the final step of
    /// its resolution (CR 608.2n), and stack-zone reads (its targets, "spells
    /// on the stack") find its entry here. Cast spells recorded one when
    /// cast; a copy or a spell put onto the stack without being cast gets
    /// one now.
    pub fn record_resolving_spell_lki(&mut self, entry: &StackEntry) {
        if entry.is_ability || self.turn_store.cast_spell_lki.contains_key(&entry.object_id) {
            return;
        }
        let Some(object) = self.object(entry.object_id) else {
            return;
        };
        if object.zone != Zone::Stack {
            return;
        }
        let object = object.clone();
        self.turn_store
            .cast_spell_lki
            .insert(entry.object_id, std::sync::Arc::new((object, entry.clone())));
    }

    /// Pops and returns the top item from the stack.
    pub fn pop_from_stack(&mut self) -> Option<StackEntry> {
        let entry = self.stack.pop();
        if entry.is_some() {
            self.bump_mutation_revision();
            self.mark_continuous_state_dirty();
        }
        entry
    }

    /// Returns true if the stack is empty.
    pub fn stack_is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    /// Returns the number of players still in the game.
    pub fn players_in_game(&self) -> usize {
        self.players.iter().filter(|p| p.is_in_game()).count()
    }

    /// Returns true when the match is using commander designations.
    pub fn is_commander_game(&self) -> bool {
        self.players
            .iter()
            .any(|player| !player.commanders.is_empty())
    }

    /// Returns true if this player's turn-one draw-step draw should be skipped.
    ///
    /// CR 103.8a applies to every two-player game, including two-player
    /// Commander; only other multiplayer games are exempt (CR 103.8c).
    pub fn should_skip_first_turn_draw(&self, player_id: PlayerId) -> bool {
        // CR 103.8a skips the draw step of the turn's own beginning phase.
        // Extra phases and individually added draw steps have their own occurrences.
        if self.turn_store.main_phases_started_this_turn > 0
            || self.turn_store.active_added_step.is_some()
            || self.turn_store.phase_schedule_continuation.is_some()
        {
            return false;
        }
        if self.turn.turn_number == 1
            && let Some(profile) = self.two_headed_giant()
        {
            return profile.team_index(player_id) == Some(profile.starting_team());
        }
        self.turn.turn_number == 1
            && self.turn.active_player == player_id
            && self.turn_store.turn_order.first().copied() == Some(player_id)
            && self.players.len() == 2
    }

    // =========================================================================
    // Object Dual-Identity Helpers (id vs stable_id)
    // =========================================================================
    //
    // Objects have two identifiers:
    // - `id`: Changes on each zone change (per MTG rule 400.7)
    // - `stable_id`: Stable identifier that persists across zone changes
    //
    // Commander tracking uses the original ObjectId, which becomes the stable_id
    // after zone changes. These helpers abstract over this complexity.

    /// Check if an object is a commander (by current ID or stable_id).
    ///
    /// This handles the dual-identity nature of objects where zone changes
    /// create new IDs but stable_id persists.
    pub fn is_commander(&self, obj_id: ObjectId) -> bool {
        self.commander_identity(obj_id).is_some()
    }

    /// Find an object by its stable_id (stable identifier).
    ///
    /// Returns the current ObjectId of the object with the given stable_id,
    /// or None if no such object exists.
    pub fn find_object_by_stable_id(&self, stable_id: StableId) -> Option<ObjectId> {
        let id = *self.stable_id_index.get(&stable_id)?;
        self.objects
            .get(&id)
            .filter(|o| o.stable_id == stable_id)
            .map(|o| o.id)
    }

    /// Whether this player controls the permanent representing the designated card.
    fn controls_commander_card(&self, player: PlayerId, commander: ObjectId) -> bool {
        self.current_commander_object(commander)
            .and_then(|id| self.object(id))
            .is_some_and(|object| {
                object.zone == Zone::Battlefield
                    && !self.is_phased_out(object.id)
                    && self.controller_of(object) == player
            })
    }

    /// Whether the player controls one of their own commanders (CR 903.3b–d).
    pub fn player_controls_own_commander(&self, player: PlayerId) -> bool {
        self.player(player).is_some_and(|owner| {
            owner.get_commanders().iter().any(|&id| self.controls_commander_card(player, id))
        })
    }

    /// Whether the player controls any player's commander (CR 903.3d).
    pub fn player_controls_a_commander(&self, player: PlayerId) -> bool {
        self.players.iter().flat_map(|owner| owner.get_commanders()).any(|&id| {
            self.controls_commander_card(player, id)
        })
    }

    // =========================================================================
    // FilterContext Factory Methods
    // =========================================================================

    /// Create a FilterContext for a controller and optional source.
    ///
    /// This factory method ensures consistent FilterContext construction across
    /// the codebase. It properly populates:
    /// - `you` - the controller
    /// - `source` - the source object (if any)
    /// - `active_player` - the current active player
    /// - `opponents` - all opponents of the controller
    /// - `your_commanders` - the controller's commander IDs
    ///
    /// Use `filter_context_for_combat()` if you also need combat context.
    pub fn filter_context_for(
        &self,
        controller: PlayerId,
        source: Option<ObjectId>,
    ) -> crate::target::FilterContext {
        self.filter_context_with_range_source(controller, source, source)
    }

    /// An intervening-if check can omit the object binding for "other" and
    /// still use the actual ability source for its range of influence.
    pub(crate) fn filter_context_with_range_source(
        &self,
        controller: PlayerId,
        source: Option<ObjectId>,
        range_source: Option<ObjectId>,
    ) -> crate::target::FilterContext {
        let eligible_player = |player| self.player_is_within_source_range(controller, player, range_source);
        let opponents = self
            .players
            .iter()
            .filter(|p| {
                p.is_in_game() && self.are_opponents(controller, p.id) && eligible_player(p.id)
            })
            .map(|p| p.id)
            .collect();
        let teammates = self
            .players
            .iter()
            .filter(|p| {
                p.is_in_game() && self.are_teammates(controller, p.id) && eligible_player(p.id)
            })
            .map(|p| p.id)
            .collect();

        let your_commanders = self
            .player(controller)
            .map(|p| p.commanders.clone())
            .unwrap_or_default();

        let mut tagged_objects = std::collections::HashMap::new();
        let mut tagged_players = std::collections::HashMap::new();
        if let Some(initiative_holder) = self.initiative() {
            tagged_players.insert(
                crate::tag::TagKey::from(crate::tag::INITIATIVE_HOLDER_TAG),
                vec![initiative_holder],
            );
        }
        if let Some(source_id) = source
            && let Some(source_obj) = self.object(source_id)
        {
            tagged_objects.extend(source_obj.cast_tagged_objects.clone());
            let source_exiled = self
                .get_exiled_with_source_links(source_id)
                .iter()
                .filter_map(|id| self.object(*id))
                .filter(|object| object.zone == crate::zone::Zone::Exile)
                .map(|object| crate::snapshot::ObjectSnapshot::from_object(object, self))
                .collect::<Vec<_>>();
            if !source_exiled.is_empty() {
                tagged_objects.insert(crate::tag::SOURCE_EXILED_TAG.into(), source_exiled);
            }
            tagged_objects.insert(
                crate::tag::TagKey::from(crate::tag::SOURCE_OBJECT_TAG),
                vec![crate::snapshot::ObjectSnapshot::from_object(
                    source_obj, self,
                )],
            );
            if let Some(chosen) = self.chosen_object(source_id) {
                tagged_objects.insert(
                    crate::tag::TagKey::from(crate::tag::CHOSEN_OBJECTS_TAG),
                    vec![chosen.clone()],
                );
            }
            // "one of the chosen players" (Sower of Discord): the players
            // this source chose.
            let chosen_players = self.chosen_players(source_id);
            if !chosen_players.is_empty() {
                tagged_players.insert(
                    crate::tag::TagKey::from(crate::tag::SOURCE_CHOSEN_PLAYERS_TAG),
                    chosen_players,
                );
            }
            // "players who chose war" (Archangel of Strife): the players
            // whose recorded option for this source is that option.
            for (player, option) in self.player_named_option_choices(source_id) {
                let players: &mut Vec<PlayerId> = tagged_players
                    .entry(ironsmith_core::player_option_choice_tag(option))
                    .or_default();
                if !players.contains(player) {
                    players.push(*player);
                }
            }
            if let Some(attached_target) = source_obj.attached_to {
                match attached_target {
                    AttachmentTarget::Object(attached_id) => {
                        if let Some(attached_obj) = self.object(attached_id) {
                            let attached_snapshot =
                                crate::snapshot::ObjectSnapshot::from_object(attached_obj, self);
                            // Both authored references name this source's host.
                            // Copy/type effects can change Aura into Equipment
                            // without changing the attachment relation or the
                            // printed fields stored on Object. Read the relation,
                            // not those fields (or recursively calculated types).
                            for tag in ["enchanted", "equipped"] {
                                tagged_objects.insert(
                                    crate::tag::TagKey::from(tag),
                                    vec![attached_snapshot.clone()],
                                );
                            }
                        }
                    }
                    AttachmentTarget::Player(attached_player) => {
                        tagged_players.insert(
                            crate::tag::TagKey::from("enchanted"),
                            vec![attached_player],
                        );
                    }
                }
            }
        }

        // Resolution-time filters need the same defending-player domain as
        // target announcement. An attacking source identifies its own defender;
        // a combat spell can refer to any player currently being attacked.
        let mut defending_players = Vec::new();
        if let Some(target) = source.and_then(|id| self.current_attack_target_across_lanes(id)) {
            defending_players.extend(crate::combat_state::defending_player_for_attack_target(self, target));
        } else if let Some(combat) = &self.combat {
            for attacker in &combat.attackers {
                if let Some(player) =
                    crate::combat_state::defending_player_for_attack_target(self, &attacker.target)
                {
                    let players = if self.shared_team_turns_enabled() {
                        self.team_players_for(player)
                    } else {
                        vec![player]
                    };
                    for player in players {
                        if !defending_players.contains(&player) {
                            defending_players.push(player);
                        }
                    }
                }
            }
        }
        let defending_player = (defending_players.len() == 1).then(|| defending_players[0]);
        crate::target::FilterContext {
            you: Some(controller),
            source,
            source_snapshot: None,
            source_number_owner: None,
            caster: None,
            prospective_cast: None,
            active_player: self.active_player_id(),
            opponents,
            teammates,
            players_in_range: self.range_players_for_source(controller, range_source),
            defending_player,
            defending_players,
            defending_player_reference: None,
            attacking_player: None,
            attacking_players: Vec::new(),
            your_commanders,
            iterated_player: None,
            x_value: None,
            counter_removal_declaration: None,
            chosen_player: source.and_then(|source_id| self.chosen_player(source_id)),
            target_players: Vec::new(),
            target_objects: Vec::new(),
            resolution_chosen_objects: false,
            tagged_objects,
            tagged_players,
            effect_outcomes: std::collections::HashMap::new(),
            stack_entry: None,
            filter_candidate_players: None,
            departed_battlefield_lookback: None,
            triggering_event: None,
            event_value_amount: None,
        }
    }

    /// Create a FilterContext with combat context.
    ///
    /// This extends `filter_context_for()` with combat-specific fields:
    /// - `defending_player` - the player being attacked
    /// - `attacking_player` - the player who declared attackers
    pub fn filter_context_for_combat(
        &self,
        controller: PlayerId,
        source: Option<ObjectId>,
        defending_player: Option<PlayerId>,
        attacking_player: Option<PlayerId>,
    ) -> crate::target::FilterContext {
        let mut ctx = self.filter_context_for(controller, source);
        ctx.defending_player = defending_player;
        ctx.attacking_player = attacking_player;
        ctx.defending_players.clear();
        ctx.attacking_players = if self.shared_team_turns_enabled() {
            attacking_player
                .map(|player| self.team_players_for(player))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        ctx
    }

    /// Colors available to effects such as Command Tower. With no commander this set is empty.
    pub fn get_commander_color_identity(&self, player: PlayerId) -> crate::color::ColorSet {
        self.defined_commander_color_identity(player).unwrap_or_default()
    }

    /// CR 903.4f distinguishes an undefined identity from a commander's defined, empty identity.
    pub(crate) fn defined_commander_color_identity(&self, player: PlayerId) -> Option<crate::color::ColorSet> {
        let owner = self.player(player)?;
        if owner.get_commanders().is_empty() {
            return None;
        }

        let mut identity = crate::color::ColorSet::COLORLESS;
        for &commander_id in owner.get_commanders() {
            // CR 903.4a: the identity established when the commander was
            // designated. The lookups below cover commanders designated
            // without a recorded identity (e.g. hand-built states).
            if let Some(fixed) = owner.commander_color_identities.get(&commander_id) {
                identity = identity.union(*fixed);
                continue;
            }
            // Try to find the commander object - it might be on battlefield,
            // in command zone, or elsewhere
            if let Some(obj) = self.object(commander_id) {
                identity = identity.union(self.commander_object_color_identity(obj));
            } else if let Some(obj) = self
                .objects
                .values()
                .find(|obj| obj.stable_id == StableId::from(commander_id))
            {
                // Commander might have moved zones and have a different ID.
                identity = identity.union(self.commander_object_color_identity(obj));
            } else if let Some(component_identity) =
                self.combined_commander_component_color_identity(commander_id)
            {
                identity = identity.union(component_identity);
            }
        }

        Some(identity)
    }

    /// Color identity of a commander card that is currently a component of a
    /// merged (CR 730) or melded (CR 712.4a) permanent, so it has no object of
    /// its own. Read from the component's printed front face (CR 903.4a).
    fn combined_commander_component_color_identity(
        &self,
        commander_id: ObjectId,
    ) -> Option<crate::color::ColorSet> {
        let commander_stable_id = StableId::from(commander_id);
        for &permanent_id in &self.battlefield {
            let Some(permanent) = self.object(permanent_id) else {
                continue;
            };
            if let Some(component) = self
                .merged_permanent(permanent.stable_id)
                .and_then(|merged| {
                    merged
                        .components
                        .iter()
                        .find(|component| component.object.stable_id == commander_stable_id)
                })
            {
                return Some(self.commander_object_color_identity(&component.destination_object));
            }
            if let Some(component) = self
                .melded_permanent(permanent.stable_id)
                .and_then(|melded| {
                    melded
                        .components
                        .iter()
                        .find(|component| component.stable_id == commander_stable_id)
                })
            {
                return self
                    .linked_face_definition_by_name_or_id(Some(&component.name), None)
                    .map(|definition| definition.card.color_identity());
            }
        }
        None
    }

    /// A card's color identity (CR 903.4): its own mana cost, color
    /// indicator and rules-text mana symbols plus those of its linked face
    /// (the back face of a double-faced card, the other half of a split or
    /// Adventure card; CR 903.4c-d). A face-down object shows only what its
    /// overlay shows.
    pub fn object_color_identity(&self, object: &crate::object::Object) -> crate::color::ColorSet {
        let mut identity = object.color_identity();
        if !self.is_face_down(object.id)
            && let Some(&color) = self.commander_tracking.pregame_colors.get(&object.stable_id)
        {
            identity = identity.with(color);
        }
        if !self.is_face_down(object.id)
            && let Some(other_face) = self.linked_face_definition_by_name_or_id(
                object.other_face_name.as_deref(),
                object.other_face,
            )
        {
            identity = identity.union(other_face.card.color_identity());
        }
        identity
    }

    pub(crate) fn commander_object_color_identity(
        &self,
        object: &crate::object::Object,
    ) -> crate::color::ColorSet {
        // CR 903.4a: color identity is established before the game begins and
        // doesn't change, so a face-down commander keeps its printed identity.
        let mut identity = object.printed_color_identity();
        if let Some(other_face) = self.linked_face_definition_by_name_or_id(
            object.other_face_name.as_deref(),
            object.other_face,
        ) {
            identity = identity.union(other_face.card.color_identity());
        }
        // CR 903.4b: a color chosen before the game by the commander's own
        // "is the chosen color" ability is part of its color identity.
        if let Some(color) = self.chosen_color(object.id)
            && object.abilities.iter().any(|ability| {
                matches!(
                    &ability.kind,
                    crate::ability::AbilityKind::Static(static_ability)
                        if static_ability.id()
                            == crate::static_abilities::StaticAbilityId::SetChosenColor
                )
            })
        {
            identity = identity.union(crate::color::ColorSet::from(color));
        }
        identity
    }

    // =========================================================================
    // Battlefield State Extension Map Helpers
    // =========================================================================

    /// Check if a permanent is tapped.
    pub fn is_tapped(&self, id: ObjectId) -> bool {
        self.note_tapped_state_read();
        self.battlefield_flags.tapped_permanents.contains(&id)
    }

    /// Reads tapped state into a captured record (an `ObjectSnapshot`)
    /// without counting as a derivation's read; whoever consumes the captured
    /// value records it then (`FilterSubject::tapped`).
    pub(crate) fn is_tapped_for_capture(&self, id: ObjectId) -> bool {
        self.battlefield_flags.tapped_permanents.contains(&id)
    }

    /// Tap a permanent.
    pub fn tap(&mut self, id: ObjectId) {
        if self.battlefield_flags_mut().tapped_permanents.insert(id) {
            self.mark_tapped_state_changed(id);
        }
    }

    /// Untap a permanent.
    pub fn untap(&mut self, id: ObjectId) {
        // "Can't become untapped" prohibits the event itself (CR 614.17b
        // style "can't"): nothing untaps the permanent.
        if self
            .effect_store
            .cant_effects
            .cant_become_untapped
            .contains(&id)
        {
            return;
        }
        let changed = self.battlefield_flags_mut().tapped_permanents.remove(&id);
        if !changed {
            return;
        }

        self.mark_tapped_state_changed(id);
        if self
            .battlefield_flags
            .phase_out_holds_release_on_untap
            .contains(&id)
        {
            // A one-shot "phase out until" duration ending on this untap.
            self.release_phase_out_holds_for_source(id);
        }
        let removed_continuous = self
            .effect_store
            .continuous_effects
            .remove_effects_from_source_with_duration(id, crate::effect::Until::SourceUntaps);
        let restriction_count = self.effect_store.restriction_effects.len();
        self.effect_store.restriction_effects.retain(|effect| {
            !(effect.source == id && effect.duration == crate::effect::Until::SourceUntaps)
        });
        let removed_restrictions = self.effect_store.restriction_effects.len() != restriction_count;
        let goad_count = self.effect_store.goad_effects.len();
        self.effect_store.goad_effects.retain(|effect| {
            !(effect.source == id && effect.duration == crate::effect::Until::SourceUntaps)
        });
        let removed_goad = self.effect_store.goad_effects.len() != goad_count;
        self.effect_store.trigger_multiplier_effects.retain(|effect| {
            !(effect.source == id && effect.duration == crate::effect::Until::SourceUntaps)
        });
        // "For as long as this creature remains tapped" delayed registrations
        // (Giant Oyster) end as their source untaps (CR 611.2b).
        self.effect_store
            .delayed_triggers
            .retain(|delayed| delayed.while_source_tapped != Some(id));

        if removed_continuous || removed_restrictions || removed_goad {
            self.mark_continuous_state_dirty();
        }
        // Static restrictions may themselves depend on tapped state.
        match self.runtime_cache.cant_update_deferral.get() {
            Some(_) => self.runtime_cache.cant_update_deferral.set(Some(true)),
            None => self.update_cant_effects(),
        }
    }

    /// Runs `untaps`, a set of simultaneous untap events, rebuilding the
    /// can't-effect tracker once afterwards rather than once per permanent.
    /// Untapping one permanent of the set cannot change whether another of
    /// the same set can untap: every replacement was already prepared.
    pub(crate) fn with_batched_untaps<T>(&mut self, untaps: impl FnOnce(&mut Self) -> T) -> T {
        let outer = self.runtime_cache.cant_update_deferral.replace(Some(false));
        let result = untaps(self);
        let pending = self.runtime_cache.cant_update_deferral.replace(outer) == Some(true);
        if pending {
            match outer {
                Some(_) => self.runtime_cache.cant_update_deferral.set(Some(true)),
                None => self.update_cant_effects(),
            }
        }
        result
    }

    fn mark_tapped_state_changed(&mut self, id: ObjectId) {
        if self.tapped_state_change_can_stay_local(id) {
            self.mark_object_state_changed_keeping_characteristics(id);
        } else {
            self.mark_continuous_state_dirty();
        }
    }

    fn tapped_state_change_can_stay_local(&self, id: ObjectId) -> bool {
        // Every retained derivation records whether it read tapped state
        // (`derived_tap_read_scope`). If none did since the last global
        // invalidation, no cached result can change when this permanent taps.
        self.continuous_state_is_clean()
            && self
                .object(id)
                .is_some_and(|object| object.zone == Zone::Battlefield)
            && !self.derived_state_read_tapped()
    }

    pub(super) fn mark_face_down_state_changed(&mut self, id: ObjectId) {
        self.effect_store.continuous_effects.record_face_change(id);
        self.restamp_object_stickers(id);
        self.mark_object_changed_and_continuous_state_dirty(id);
    }

    pub(super) fn mark_summoning_sickness_changed(&mut self, id: ObjectId) {
        self.mark_object_changed_and_continuous_state_dirty(id);
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{LinkedFaceLayout, PowerToughness};
    use crate::cards::CardDefinitionBuilder;
    use crate::color::Color;
    use crate::ids::CardId;
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::types::CardType;
    use crate::zone::Zone;

    #[test]
    fn commander_color_identity_unions_both_linked_faces() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let front_id = CardId::from_raw(90_001);
        let back_id = CardId::from_raw(90_002);

        let front = CardDefinitionBuilder::new(front_id, "Front Commander")
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::White]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .other_face(back_id)
            .other_face_name("Back Commander")
            .linked_face_layout(LinkedFaceLayout::TransformLike)
            .build();
        let back = CardDefinitionBuilder::new(back_id, "Back Commander")
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Black]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .other_face(front_id)
            .other_face_name("Front Commander")
            .linked_face_layout(LinkedFaceLayout::TransformLike)
            .build();
        game.register_linked_face_definition(&front);
        game.register_linked_face_definition(&back);

        let commander = game.create_object_from_definition(&front, alice, Zone::Command);
        game.player_mut(alice)
            .expect("Alice should exist")
            .add_commander(commander);

        let identity = game.get_commander_color_identity(alice);
        assert!(identity.contains(Color::White));
        assert!(identity.contains(Color::Black));
        assert_eq!(identity.count(), 2);
    }
}

#[cfg(test)]
mod last_turn_attack_tests {
    use super::*;
    #[test]
    fn last_turn_attack_condition_uses_objects_controller_history() {
        use crate::ObjectFilter;
        use crate::card::CardBuilder;
        use crate::effect::Condition;
        use crate::effects::EffectContext as ExecutionContext;
        use crate::object::AttachmentTarget;
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = game.players[0].id;
        let bob = game.players[1].id;
        let creature = CardBuilder::new(CardId::new(), "History Creature")
            .card_types(vec![CardType::Creature])
            .build();
        let host = game.create_object_from_card(&creature, bob, Zone::Battlefield);
        let aura_card = CardBuilder::new(CardId::new(), "History Aura")
            .card_types(vec![CardType::Enchantment])
            .build();
        let aura = game.create_object_from_card(&aura_card, alice, Zone::Battlefield);
        game.object_mut(aura).unwrap().attached_to = Some(AttachmentTarget::Object(host));
        for (source, controller, filter) in [
            (host, bob, ObjectFilter::source()),
            (aura, alice, ObjectFilter::tagged("enchanted")),
        ] {
            let condition = Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::ObjectAttackedDuringControllersLastTurn(
                    filter,
                ),
            );
            let ctx = ExecutionContext::new_default(source, controller);
            game.object_mut(host).unwrap().abilities = std::sync::Arc::new(vec![]);
            game.object_mut(aura).unwrap().abilities = std::sync::Arc::new(vec![]);
            game.turn_store.last_turn_history_by_player.clear();
            assert!(
                !crate::condition_eval::evaluate_condition_resolution(&game, &condition, &ctx)
                    .unwrap()
            );
            let mut history = crate::turn_history::TurnHistory::default();
            history.creatures_attacked_this_turn.insert(host);
            game.turn_store
                .last_turn_history_by_player
                .insert(alice, history.clone());
            assert!(
                !crate::condition_eval::evaluate_condition_resolution(&game, &condition, &ctx)
                    .unwrap(),
                "wrong player's turn"
            );
            game.turn_store
                .last_turn_history_by_player
                .insert(bob, history);
            assert!(
                crate::condition_eval::evaluate_condition_resolution(&game, &condition, &ctx)
                    .unwrap()
            );
            let suppression = crate::static_abilities::StaticAbility::doesnt_untap();
            let grant = if source == host {
                crate::static_abilities::StaticAbility::new(
                    crate::static_abilities::GrantAbility::source(suppression)
                        .with_condition(condition.clone()),
                )
            } else {
                crate::static_abilities::StaticAbility::new(
                    crate::static_abilities::AttachedAbilityGrant::new(
                        crate::ability::Ability::static_ability(suppression),
                        "conditional untap restriction".to_string(),
                    )
                    .with_condition(condition.clone()),
                )
            };
            game.object_mut(source).unwrap().abilities =
                std::sync::Arc::new(vec![crate::ability::Ability::static_ability(grant)]);
            game.turn.active_player = bob;
            game.tap(host);
            crate::turn::execute_untap_step(&mut game);
            assert!(
                game.is_tapped(host),
                "active restriction must prevent untapping"
            );
            // Advance through a turn with no attack so history and caches
            // change through the same path used by normal gameplay.
            game.next_turn();
            game.next_turn();
            assert!(
                !crate::condition_eval::evaluate_condition_resolution(&game, &condition, &ctx)
                    .unwrap(),
                "older attack must expire"
            );
            crate::turn::execute_untap_step(&mut game);
            assert!(
                !game.is_tapped(host),
                "expired restriction must allow untapping"
            );
        }
    }
}

#[cfg(test)]
mod stack_characteristic_invalidation_tests {
    use super::*;

    #[test]
    fn stack_entry_changes_invalidate_characteristics_before_replacement_refresh() {
        use crate::ability::Ability;
        use crate::card::CardBuilder;
        use crate::filter::StackObjectKind;
        use crate::static_abilities::StaticAbility;
        use crate::types::{CardType, Subtype, SubtypeFamily};
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = game.players[0].id;
        let grant = CardBuilder::new(CardId::new(), "Stack type grant")
            .card_types(vec![CardType::Artifact])
            .build();
        let source = game.create_object_from_card(&grant, alice, Zone::Battlefield);
        let mut filter = crate::target::ObjectFilter::creature();
        filter.zone = Some(Zone::Stack);
        filter.stack_kind = Some(StackObjectKind::Spell);
        // CR 601.2a makes a live stack object a spell before its entry is
        // pushed; a target requirement keeps the match tied to the entry.
        filter.targets_player = Some(crate::target::PlayerFilter::Opponent);
        game.object_mut(source).unwrap().abilities =
            std::sync::Arc::new(vec![Ability::static_ability(
                StaticAbility::add_all_subtypes_of_family(filter, SubtypeFamily::Creature),
            )]);
        let spell = CardBuilder::new(CardId::new(), "Stack type subject")
            .card_types(vec![CardType::Creature])
            .build();
        let id = game.create_object_from_card(&spell, alice, Zone::Stack);
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        assert!(!game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
        game.push_to_stack(StackEntry::new(id, alice).with_targets(vec![crate::game_state::Target::Player(game.players[1].id)]));
        assert!(game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
        let checkpoint = game.clone();
        assert!(
            checkpoint
                .current_subtypes(id)
                .unwrap()
                .contains(&Subtype::Elf)
        );
        assert_eq!(game.pop_from_stack().unwrap().object_id, id);
        assert!(!game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        assert!(!game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
    }
    #[test]
    fn direct_stack_mutation_invalidates_characteristics_and_preserves_checkpoint() {
        use crate::ability::Ability;
        use crate::card::CardBuilder;
        use crate::filter::StackObjectKind;
        use crate::static_abilities::StaticAbility;
        use crate::types::{CardType, Subtype, SubtypeFamily};
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = game.players[0].id;
        let grant = CardBuilder::new(CardId::new(), "Stack type grant")
            .card_types(vec![CardType::Artifact])
            .build();
        let source = game.create_object_from_card(&grant, alice, Zone::Battlefield);
        let mut filter = crate::target::ObjectFilter::creature();
        filter.zone = Some(Zone::Stack);
        filter.stack_kind = Some(StackObjectKind::Spell);
        // CR 601.2a makes a live stack object a spell before its entry is
        // pushed; a target requirement keeps the match tied to the entry.
        filter.targets_player = Some(crate::target::PlayerFilter::Opponent);
        filter.controller = Some(crate::target::PlayerFilter::You);
        game.object_mut(source).unwrap().abilities =
            std::sync::Arc::new(vec![Ability::static_ability(
                StaticAbility::add_all_subtypes_of_family(filter, SubtypeFamily::Creature),
            )]);
        let spell = CardBuilder::new(CardId::new(), "Stack type subject")
            .card_types(vec![CardType::Creature])
            .build();
        let id = game.create_object_from_card(&spell, alice, Zone::Stack);
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        assert!(!game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
        game.stack.push(StackEntry::new(id, alice).with_targets(vec![crate::game_state::Target::Player(game.players[1].id)]));
        assert!(game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
        let checkpoint = game.clone();
        assert!(
            checkpoint
                .current_subtypes(id)
                .unwrap()
                .contains(&Subtype::Elf)
        );
        // Changing an existing entry must invalidate as well as insertion.
        game.stack[0].is_ability = true;
        assert!(!game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
        assert!(
            checkpoint
                .current_subtypes(id)
                .unwrap()
                .contains(&Subtype::Elf)
        );
        game.stack[0].is_ability = false;
        assert!(game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
        // Restoring an independently cloned stack is another mutation source.
        game.stack.clear();
        assert!(!game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
        game.stack = checkpoint.stack.clone();
        assert!(game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
        assert_eq!(game.stack.remove(0).object_id, id);
        assert!(!game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        assert!(!game.current_subtypes(id).unwrap().contains(&Subtype::Elf));
    }
}
