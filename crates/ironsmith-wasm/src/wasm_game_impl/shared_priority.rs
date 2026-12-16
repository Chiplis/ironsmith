// Public permissions, indexed by active seat. A zero bit always returns the
// decision to its owner, including stops that depend on private information.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StackPermission {
    Hold,
    Pass,
    Own,
    Current,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SharedPriorityPolicy {
    windows: Vec<u16>,
    stack: StackPermission,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    turn: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct SharedPriorityGrant {
    policy: SharedPriorityPolicy,
    // Capture the original stack once, just like a one-shot stack yield.
    // Only the stable identities participate in the public digest.
    #[serde(skip)]
    stack_ids: Vec<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    stack_identity: Vec<(bool, u64)>,
}

pub(super) type SharedPriorityGrants = std::collections::BTreeMap<u8, SharedPriorityGrant>;

// The sidecar belongs to the signed decision command. Keep it outside the
// rules command so replay answers, cost checks and loop steps are unchanged.
#[derive(Deserialize)]
struct PriorityUpdate {
    #[serde(default)]
    priority_policy: Option<SharedPriorityPolicy>,
}

impl PriorityUpdate {
    fn decode(command: &JsValue) -> Result<Option<SharedPriorityPolicy>, JsValue> {
        serde_wasm_bindgen::from_value::<Self>(command.clone())
            .map(|update| update.priority_policy)
            .map_err(|error| payment_disclosure_error(&format!("invalid priority policy: {error}")))
    }
}

impl WasmGame {
    fn priority_policy_views(&self) -> Vec<Option<SharedPriorityPolicy>> {
        self.game
            .players
            .iter()
            .map(|p| {
                self.priority_grants
                    .get(&p.id.0)
                    .map(|grant| grant.policy.clone())
            })
            .collect()
    }

    fn set_priority_policy(
        &mut self,
        player: u8,
        policy: SharedPriorityPolicy,
    ) -> Result<(), JsValue> {
        if self.game_over.is_some()
            || !self
                .game
                .player(PlayerId(player))
                .is_some_and(|p| p.is_in_game())
            || policy.windows.len() != self.game.players.len()
            || policy.windows.iter().any(|mask| *mask >= 1 << 11)
            || policy
                .turn
                .is_some_and(|turn| turn != self.game.turn.turn_number)
            || (policy.stack == StackPermission::Current && self.game.stack.is_empty())
        {
            return Err(payment_disclosure_error("invalid shared priority policy"));
        }
        self.cached_snapshot = None;
        if policy.stack == StackPermission::Hold && policy.windows.iter().all(|mask| *mask == 0) {
            self.priority_grants.remove(&player);
        } else {
            let current = policy.stack == StackPermission::Current;
            self.priority_grants.insert(
                player,
                SharedPriorityGrant {
                    policy,
                    stack_ids: if current {
                        self.pass_stack_ids()
                    } else {
                        vec![]
                    },
                    stack_identity: if current {
                        self.pass_stack_identity()
                    } else {
                        vec![]
                    },
                },
            );
        }
        Ok(())
    }

    // Wire bit order matches SHARED_PRIORITY_WINDOWS in shared-priority.js.
    fn shared_priority_bit(&self) -> Option<u16> {
        let bit = match (self.game.turn.phase, self.game.turn.step) {
            (Phase::Beginning, Some(Step::Upkeep)) => 0,
            (Phase::Beginning, Some(Step::Draw)) => 1,
            (Phase::FirstMain, None) => 2,
            (Phase::Combat, Some(Step::BeginCombat)) => 3,
            (Phase::Combat, Some(Step::DeclareAttackers)) => 4,
            (Phase::Combat, Some(Step::DeclareBlockers)) => 5,
            (Phase::Combat, Some(Step::CombatDamage)) => {
                match combat_damage_step_for_runner(self.runner.as_ref()) {
                    Some("first_strike") => 6,
                    Some("regular") => 7,
                    _ => return None,
                }
            }
            (Phase::Combat, Some(Step::EndCombat)) => 8,
            (Phase::NextMain, None) => 9,
            (Phase::Ending, Some(Step::End)) => 10,
            _ => return None,
        };
        Some(1 << bit)
    }

    fn expire_shared_priority(&mut self) {
        let turn = self.game.turn.turn_number;
        let stack = self
            .priority_grants
            .values()
            .any(|g| g.policy.stack == StackPermission::Current)
            .then(|| self.pass_stack_ids());
        self.priority_grants.retain(|_, grant| {
            grant.policy.turn.is_none_or(|t| t == turn)
                && (grant.policy.stack != StackPermission::Current
                    || stack.as_ref().is_some_and(|ids| {
                        !ids.is_empty() && ids.iter().all(|id| grant.stack_ids.contains(id))
                    }))
        });
    }

    fn shared_priority_permits_pass(&self) -> bool {
        if self.pregame.is_some()
            || self.game_over.is_some()
            || self.loop_shortcut.is_some()
            || !self.pass_intents.is_empty()
            || self.pending_priority_decision_is_stale()
            || self.active_viewed_cards.is_some()
            || !self.active_audit_viewed_cards.is_empty()
            || !self.last_crypto_requirements.is_empty()
            || self.payment_disclosure.is_some()
        {
            return false;
        }
        let Some(DecisionContext::Priority(priority)) = &self.pending_decision else {
            return false;
        };
        if !priority
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PassPriority))
            || self.game.controlling_player_for(priority.player) != priority.player
        {
            return false;
        }
        let Some(grant) = self.priority_grants.get(&priority.player.0) else {
            return false;
        };
        if let Some(top) = self.game.stack.last() {
            return match grant.policy.stack {
                StackPermission::Hold => false,
                StackPermission::Own => top.controller == priority.player,
                StackPermission::Pass | StackPermission::Current => true,
            };
        }
        let active = usize::from(self.game.turn.active_player.0);
        grant.policy.windows.get(active).is_some_and(|mask| {
            self.shared_priority_bit()
                .is_some_and(|bit| mask & bit != 0)
        })
    }

    fn dispatch_with_priority_policy(
        &mut self,
        command: UiCommand,
        update: Option<SharedPriorityPolicy>,
        decode_ms: f64,
    ) -> Result<JsValue, JsValue> {
        // Leave local play, explicit shortcuts and control messages on their
        // original paths. An out-of-turn preference edit never takes priority.
        if self.loop_shortcut.is_some()
            || matches!(
                command,
                UiCommand::SetPriorityPolicy { .. }
                    | UiCommand::CancelPriorityYield { .. }
                    | UiCommand::PriorityYield { .. }
                    | UiCommand::ProposeLoopShortcut { .. }
                    | UiCommand::RespondLoopShortcut { .. }
                    | UiCommand::StepLoopShortcut { .. }
                    | UiCommand::CancelLoopShortcut { .. }
            )
        {
            if update.is_some() {
                return Err(payment_disclosure_error(
                    "unexpected priority policy on control command",
                ));
            }
            return self.dispatch_typed_command(command, decode_ms);
        }
        if self.priority_grants.is_empty() && update.is_none() {
            return self.dispatch_typed_command(command, decode_ms);
        }
        let before = RuntimeSavepoint::capture(self);
        if let Some(policy) = update {
            let actor = self
                .pending_decision
                .as_ref()
                .ok_or_else(|| payment_disclosure_error("no decision for policy"))?
                .player();
            let controller = self
                .pending_decision_game
                .as_deref()
                .unwrap_or(&self.game)
                .controlling_player_for(actor);
            self.set_priority_policy(controller.0, policy)?;
        }
        let deferred = std::mem::replace(&mut self.deferring_priority_snapshot, true);
        let cleanup = std::mem::replace(&mut self.auto_cleanup_discard, false);
        let legacy_yield = !self.pass_intents.is_empty();
        let result = self.dispatch_typed_command(command, decode_ms);
        if let Err(error) = result {
            // The ordinary transaction may have retained a disclosure retry.
            self.priority_grants = before.priority_grants;
            self.deferring_priority_snapshot = deferred;
            self.auto_cleanup_discard = cleanup;
            self.cached_snapshot = None;
            return Err(error);
        }
        let result = if legacy_yield {
            // A one-shot yield owns its stop, even if it cleared itself on
            // this command and a standing permission would pass there.
            self.expire_shared_priority();
            Ok(())
        } else {
            self.drain_shared_priority()
        };
        self.deferring_priority_snapshot = deferred;
        self.auto_cleanup_discard = cleanup;
        self.cached_snapshot = None;
        let result = result.and_then(|_| self.snapshot());
        if result.is_err() {
            before.restore(self);
        }
        result
    }

    fn drain_shared_priority(&mut self) -> Result<(), JsValue> {
        // Bound work even for a loop of triggers. The next seat can resume
        // with an ordinary signed pass. Never synthesize a non-priority choice.
        for _ in 0..256 {
            self.expire_shared_priority();
            if !self.shared_priority_permits_pass() {
                return Ok(());
            }
            self.dispatch_routed_command(
                UiCommand::PriorityAction {
                    action_index: None,
                    action_ref: Some(PriorityActionRef::PassPriority),
                },
                0.0,
            )?;
        }
        self.expire_shared_priority();
        Ok(())
    }
}

#[cfg(test)]
mod shared_priority_tests {
    use super::priority_yield_tests::priority_fixture;
    use super::*;

    fn pass() -> UiCommand {
        UiCommand::PriorityAction {
            action_index: None,
            action_ref: Some(PriorityActionRef::PassPriority),
        }
    }

    fn grant(mask: u16, stack: StackPermission) -> SharedPriorityPolicy {
        SharedPriorityPolicy {
            windows: vec![mask; 4],
            stack,
            turn: None,
        }
    }

    fn checkpoint(game: &WasmGame) -> serde_json::Value {
        serde_json::to_value(game.build_public_audit_checkpoint()).unwrap()
    }

    #[test]
    fn four_seats_stop_at_first_requested_priority_and_replay_identically() {
        let _ids = crate::test_id_counter_guard();
        let run = |perspective| {
            let mut game = priority_fixture(4, 0);
            game.perspective = PlayerId(perspective);
            for player in 1..4 {
                let windows = if player == 2 {
                    1 << 2
                } else {
                    (1 << 2) | (1 << 3)
                };
                game.set_priority_policy(player, grant(windows, StackPermission::Hold))
                    .unwrap();
            }
            let policy = grant(1 << 3, StackPermission::Hold);
            let before = checkpoint(&game);
            let serial = game.snapshot_serial;
            assert!(
                game.preview_with_priority_policy(pass(), Some(policy.clone()))
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(checkpoint(&game), before);
            assert_eq!(game.snapshot_serial, serial);
            game.dispatch_with_priority_policy(pass(), Some(policy), 0.0)
                .unwrap();
            assert_eq!(game.game.turn.step, Some(Step::BeginCombat));
            assert_eq!(game.game.turn.priority_player, Some(PlayerId(2)));
            assert_eq!(game.snapshot_serial, serial + 1);
            checkpoint(&game)
        };
        let first = run(0);
        for seat in 1..4 {
            assert_eq!(run(seat), first);
        }
    }

    #[test]
    fn four_seats_one_submission_matches_twenty_individual_stack_passes() {
        let _ids = crate::test_id_counter_guard();
        let mut manual = priority_fixture(4, 5);
        let mut commands = 0;
        while !manual.game.stack.is_empty() && commands < 24 {
            manual.dispatch_typed_command(pass(), 0.0).unwrap();
            commands += 1;
        }
        assert_eq!(commands, 20);
        let mut batched = priority_fixture(4, 5);
        for player in 1..4 {
            batched
                .set_priority_policy(player, grant(0, StackPermission::Current))
                .unwrap();
        }
        batched
            .dispatch_with_priority_policy(pass(), Some(grant(0, StackPermission::Current)), 0.0)
            .unwrap();
        assert!(batched.priority_grants.is_empty());
        assert_eq!(batched.game.player(PlayerId(0)).unwrap().life, 25);
        assert_eq!(checkpoint(&batched), checkpoint(&manual));
    }

    #[test]
    fn updates_are_reversible_do_not_pass_and_fail_closed() {
        let _ids = crate::test_id_counter_guard();
        let mut game = priority_fixture(4, 0);
        let before = checkpoint(&game);
        let allow = grant(1 << 2, StackPermission::Hold);
        let set = |policy| UiCommand::SetPriorityPolicy { player: 1, policy };
        game.dispatch_typed_command(set(allow.clone()), 0.0)
            .unwrap();
        assert_ne!(before, checkpoint(&game));
        assert_eq!(game.game.turn.priority_player, Some(PlayerId(0)));
        let saved = RuntimeSavepoint::capture(&game);
        game.dispatch_typed_command(set(grant(0, StackPermission::Hold)), 0.0)
            .unwrap();
        assert_eq!(before, checkpoint(&game));
        game.dispatch_with_priority_policy(pass(), Some(allow), 0.0)
            .unwrap();
        assert_eq!(game.game.turn.priority_player, Some(PlayerId(1)));
        saved.restore(&mut game);
        let with_grant = checkpoint(&game);
        assert!(
            game.dispatch_typed_command(set(grant(1 << 11, StackPermission::Hold)), 0.0)
                .is_err()
        );
        assert_eq!(checkpoint(&game), with_grant);
        game.dispatch_with_priority_policy(pass(), None, 0.0)
            .unwrap();
        assert_eq!(game.game.turn.priority_player, Some(PlayerId(2)));
        game.initialize_empty_match(vec!["A".into(), "B".into()], 20, 2);
        assert!(game.priority_grants.is_empty());
    }

    #[test]
    fn shared_priority_never_answers_choices_or_reuses_an_expired_grant() {
        let _ids = crate::test_id_counter_guard();
        let mut game = priority_fixture(4, 1);
        let mut policy = grant(0, StackPermission::Current);
        policy.turn = Some(game.game.turn.turn_number);
        game.set_priority_policy(0, policy).unwrap();
        game.game.stack.pop();
        game.game.push_to_stack(StackEntry::ability(
            ObjectId(100),
            PlayerId(0),
            vec![ironsmith::effect::Effect::gain_life(1)],
        ));
        game.drain_shared_priority().unwrap();
        assert!(game.priority_grants.is_empty());
        let mut policy = grant(2047, StackPermission::Pass);
        policy.turn = Some(game.game.turn.turn_number);
        game.set_priority_policy(0, policy).unwrap();
        game.pending_decision = Some(DecisionContext::Number(
            ironsmith::decisions::context::NumberContext::new(PlayerId(0), None, 0, 5, "Choose"),
        ));
        game.drain_shared_priority().unwrap();
        assert!(matches!(
            game.pending_decision,
            Some(DecisionContext::Number(_))
        ));
        game.game.turn.turn_number += 1;
        game.drain_shared_priority().unwrap();
        assert!(game.priority_grants.is_empty());
    }

    #[test]
    fn shared_priority_stops_at_the_first_crypto_boundary() {
        let _ids = crate::test_id_counter_guard();
        let mut game = priority_fixture(4, 1);
        game.game.create_hidden_card_placeholder(
            PlayerId(0),
            Zone::Library,
            0,
            "priority-draw".into(),
        );
        game.game.push_to_stack(StackEntry::ability(
            ObjectId(100),
            PlayerId(0),
            vec![ironsmith::effect::Effect::draw(1)],
        ));
        for player in 0..4 {
            game.set_priority_policy(player, grant(2047, StackPermission::Pass))
                .unwrap();
        }
        let before = checkpoint(&game);
        let preview = game.preview_with_priority_policy(pass(), None).unwrap();
        assert!(!preview.is_empty());
        assert_eq!(checkpoint(&game), before);
        game.dispatch_with_priority_policy(pass(), None, 0.0)
            .unwrap();
        assert_eq!(
            serde_json::to_value(&game.last_crypto_requirements).unwrap(),
            serde_json::to_value(&preview).unwrap()
        );
        // The owner must answer the optional casting-permission reveal before
        // the draw commits. The underlying life gain must still be untouched.
        assert!(matches!(
            &game.pending_decision,
            Some(DecisionContext::SelectObjects(objects))
                if objects.description == "You may reveal cards with a casting permission for this event"
        ));
        game.dispatch_typed_command(
            UiCommand::SelectObjects {
                object_ids: Vec::new(),
                object_stable_ids: Vec::new(),
                object_hidden_refs: Vec::new(),
            },
            0.0,
        )
        .unwrap();
        assert_eq!(game.game.stack.len(), 1);
        assert_eq!(game.game.player(PlayerId(0)).unwrap().life, 20);
    }
}
