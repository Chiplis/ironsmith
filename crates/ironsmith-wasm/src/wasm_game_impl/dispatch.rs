#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct HiddenCardMetadata {
    object_id: u64,
    incarnation: Option<u64>,
    owner: u8,
    zone: String,
    slot: u16,
    commitment: String,
    public_slot: Option<u16>,
    public_commitment: String,
    origin_slot: Option<u16>,
    origin_commitment: String,
}

// Both damage steps share Step::CombatDamage in the engine. Preserve that
// protocol field while exposing the runner's distinction to priority-stop UI.
fn combat_damage_step_for_runner(runner: Option<&ironsmith::turn_runner::TurnRunner>) -> Option<&'static str> {
    use ironsmith::turn_runner::TurnState;
    match runner?.state() {
        TurnState::CombatDamageFirstStrike | TurnState::CombatDamageFirstStrikeAssign
        | TurnState::CombatDamageFirstStrikeSbas | TurnState::CombatDamageFirstStrikePriority => Some("first_strike"),
        TurnState::CombatDamageRegular | TurnState::CombatDamageRegularAssign
        | TurnState::CombatDamageRegularSbas | TurnState::CombatDamageRegularPriority => Some("regular"),
        _ => None,
    }
}

#[cfg(test)]
#[test]
fn combat_damage_snapshot_distinguishes_both_priority_windows() {
    use ironsmith::turn_runner::{TurnRunner, TurnState};
    for (state, expected) in [
        (TurnState::CombatDamageFirstStrikePriority, Some("first_strike")),
        (TurnState::CombatDamageRegularPriority, Some("regular")),
        (TurnState::EndCombatPriority, None),
    ] {
        let runner = TurnRunner::from_state_for_sync(state);
        assert_eq!(combat_damage_step_for_runner(Some(&runner)), expected);
    }
    assert_eq!(combat_damage_step_for_runner(None), None);
}

impl WasmGame {
    fn committed_ids_including_hidden_components(&self) -> Vec<ObjectId> {
        let mut ids = self.committed_object_ids();
        for host in self.game.battlefield.iter() {
            if let Some(group) = self.game.object(*host)
                .and_then(|object| self.game.merged_permanent(object.stable_id))
            {
                ids.extend(group.components.iter().map(|c| c.object.id)
                    .filter(|id| self.game.hidden_card_info(*id).is_some()));
            }
        }
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    fn hidden_metadata_for_committed_object(&self, id: ObjectId) -> Option<HiddenCardMetadata> {
        let info = self.game.hidden_card_info(id)?;
        let (_, zone) = self.game.hidden_card_physical_object(id)?;
        Some(HiddenCardMetadata {
            object_id: id.0,
            incarnation: info.incarnation,
            owner: info.owner.0,
            zone: sync_zone_name(zone).to_string(),
            slot: info.slot,
            commitment: info.commitment.clone(),
            public_slot: info.public_slot,
            public_commitment: info.public_commitment.clone().unwrap_or_default(),
            origin_slot: info.origin_slot,
            origin_commitment: info.origin_commitment.clone().unwrap_or_default(),
        })
    }

    // A single committed-state read for hydration/authorization. No continuous
    // effects, stack programs or other executable checkpoint payloads are encoded.
    fn hidden_card_state(&self) -> serde_json::Value {
        let players = self.game.players.iter().map(|player| serde_json::json!({
            "id": player.id.0,
            "hand": player.hand.iter().map(|id| id.0).collect::<Vec<_>>(),
            "library": player.library.iter().map(|id| id.0).collect::<Vec<_>>(),
            "graveyard": player.graveyard.iter().map(|id| id.0).collect::<Vec<_>>(),
            "commanders": player.commanders.iter().map(|id| id.0).collect::<Vec<_>>(),
            "sideboard": player.sideboard.iter().map(|id| id.0).collect::<Vec<_>>(),
        })).collect::<Vec<_>>();
        let objects = self.committed_ids_including_hidden_components().into_iter().filter_map(|id| {
            let (physical, zone) = self.game.hidden_card_physical_object(id)?;
            let display_name = self.game.object(id).map_or("Hidden Card", |object| object.name.as_str());
            Some(serde_json::json!({
                "id": id.0,
                "stableId": physical.stable_id.0.0,
                "name": display_name,
                "originalCardName": physical.card.and_then(|card| self.registry.get_by_id(card))
                    .map(|definition| &definition.card.name),
                "zone": sync_zone_name(zone),
                "hiddenCard": self.hidden_metadata_for_committed_object(id),
            }))
        }).collect::<Vec<_>>();
        serde_json::json!({
            "players": players, "objects": objects,
            "exile": self.game.exile.iter().map(|id| id.0).collect::<Vec<_>>(),
        })
    }

    // Read the committed game, including
    // proposed/resolving stack objects. Never substitute pending_decision_game.
    fn committed_hidden_metadata(&self, id: ObjectId) -> Option<HiddenCardMetadata> {
        self.committed_ids_including_hidden_components().binary_search(&id).ok()?;
        self.hidden_metadata_for_committed_object(id)
    }

    fn committed_hidden_metadata_at_position(
        &self, owner: u8, position: u16, commitment: &str,
    ) -> Vec<HiddenCardMetadata> {
        self.committed_ids_including_hidden_components().into_iter()
            .filter(|id| self.game.hidden_card_info(*id).is_some_and(|info| {
                info.owner.0 == owner
                    && info.public_slot.unwrap_or(info.slot) == position
                    && info.public_commitment.as_deref().filter(|value| !value.is_empty())
                        .unwrap_or(&info.commitment) == commitment
            }))
            .filter_map(|id| self.hidden_metadata_for_committed_object(id))
            .collect()
    }
}

#[derive(Debug)]
enum ForceFaceUpError {
    ContinuousDiscovery(ironsmith::static_ability_processor::StaticEffectDiscoveryError),
    Execution(ironsmith::effects::ExecutionError),
    InvalidPermanent,
    NotTurnedFaceUp,
    PendingChoice,
    TriggerStack(String),
}

impl std::fmt::Display for ForceFaceUpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ContinuousDiscovery(error) => write!(f, "continuous state discovery failed: {error}"),
            Self::Execution(error) => write!(f, "face-up execution failed: {error:?}"),
            Self::InvalidPermanent => f.write_str("invalid permanent"),
            Self::NotTurnedFaceUp => f.write_str("permanent was not turned face up"),
            Self::PendingChoice => f.write_str("face-up action requires a choice"),
            Self::TriggerStack(error) => write!(f, "trigger stacking failed: {error}"),
        }
    }
}

#[derive(Debug)]
enum SnapshotJsonError {
    HiddenLibraryEpoch(String),
    ContinuousDiscovery(ironsmith::static_ability_processor::StaticEffectDiscoveryError),
    JsonEncoding(serde_json::Error),
    PriorityEligibility(ironsmith::effects::ExecutionError),
    PaymentAnalysis(ironsmith::effects::ExecutionError),
}

impl std::fmt::Display for SnapshotJsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HiddenLibraryEpoch(error) => write!(f, "{error}"),
            Self::ContinuousDiscovery(error) => write!(f, "snapshot refresh failed: {error}"),
            Self::PaymentAnalysis(error) => write!(f, "payment options incomplete: {error}"),
            Self::JsonEncoding(error) => write!(f, "json encode failed: {error}"),
            Self::PriorityEligibility(error) => write!(f, "priority timing refresh failed: {error}"),
        }
    }
}

#[cfg(feature = "dynamic-compile")]
#[derive(serde::Deserialize)]
struct BakedBuiltinDungeon {
    artifact: CompiledCardArtifact,
    card_id_allocation: u32,
    relocations: Vec<BakedDungeonCardRelocation>,
}

#[cfg(feature = "dynamic-compile")]
#[derive(serde::Deserialize)]
struct BakedDungeonCardRelocation {
    pointer: String,
    original: u32,
    offset: u32,
}

impl WasmGame {
    #[cfg(feature = "dynamic-compile")]
    fn materialize_baked_builtin_dungeon(baked: &BakedBuiltinDungeon) -> Result<CardDefinition, String> {
        if baked.card_id_allocation == 0 {
            return Err("builtin dungeon must reserve its definition identity".into());
        }
        baked.artifact.validate().map_err(|error| error.to_string())?;
        let mut payload = serde_json::to_value(&baked.artifact.payload.definition).map_err(|error| error.to_string())?;
        for relocation in &baked.relocations {
            if relocation.offset >= baked.card_id_allocation
                || payload.pointer(&relocation.pointer).and_then(serde_json::Value::as_u64) != Some(u64::from(relocation.original)) {
                return Err("invalid builtin dungeon identity relocation".into());
            }
        }
        // Reserve precisely the legacy compiler's allocation, including nested
        // token definitions. Never rewind live counters or retain build IDs.
        let identities: Vec<_> = (0..baked.card_id_allocation).map(|_| CardId::new()).collect();
        for relocation in &baked.relocations {
            *payload.pointer_mut(&relocation.pointer).expect("validated relocation") =
                serde_json::json!(identities[relocation.offset as usize].0);
        }
        let mut artifact = baked.artifact.clone();
        artifact.payload.definition = serde_json::from_value(payload).map_err(|error| error.to_string())?;
        artifact.refresh_checksum();
        // The original envelope was validated above; only its typed identities
        // changed, so materialize the rebased payload without recompilation.
        let definition = ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&artifact)
            .map_err(|error| error.to_string())?;
        Ok(definition)
    }

    #[cfg(feature = "dynamic-compile")]
    fn register_baked_builtin_dungeons() -> Result<usize, String> {
        static REGISTERED: std::sync::OnceLock<Result<usize, String>> = std::sync::OnceLock::new();
        REGISTERED.get_or_init(|| {
            let artifacts: Vec<BakedBuiltinDungeon> = serde_json::from_str(include_str!(concat!(
                env!("OUT_DIR"), "/builtin_dungeon_artifacts.json"
            ))).map_err(|error| format!("invalid builtin dungeon artifacts: {error}"))?;
            let mut definitions = Vec::with_capacity(artifacts.len());
            // Each independently compiled source owns its own local face IDs.
            for artifact in &artifacts {
                definitions.push(Self::materialize_baked_builtin_dungeon(artifact)?);
            }
            Self::register_dungeon_definitions(&definitions)
        }).clone()
    }
    /// Complete discovery before a snapshot can inspect payment choices, reuse
    /// a cached response, advance its serial, or consume transition/audit data.
    /// Keeping the typed boundary separate from JS encoding also lets native
    /// host tests exercise failure and retry without constructing JS errors.
    fn prepare_snapshot_continuous_state(&mut self)
        -> Result<(), ironsmith::static_ability_processor::StaticEffectDiscoveryError> {
        self.game.refresh_continuous_state()
    }

    // Share the engine's event/program owner instead of clearing the overlay
    // and manufacturing a notification after a rejected state change.
    fn force_turn_face_up_with_dm(&mut self, player: PlayerId, id: ObjectId,
        dm: &mut impl DecisionMaker) -> Result<(), ForceFaceUpError> {
        let checkpoint = self.capture_replay_checkpoint();
        let result = (|| {
            if dm.awaiting_choice() { return Err(ForceFaceUpError::PendingChoice); }
            self.game.refresh_continuous_state().map_err(ForceFaceUpError::ContinuousDiscovery)?;
            let valid = self.game.object(id).is_some_and(|object|
                object.zone == Zone::Battlefield && self.game.controller_of(object) == player);
            if !valid { return Err(ForceFaceUpError::InvalidPermanent); }
            let effect = ironsmith::effects::permanents::TurnFaceUpEffect::new(
                ironsmith::target::ChooseSpec::Source);
            let root = self.game.provenance_graph_mut().alloc_root(
                ironsmith::provenance::ProvenanceNodeKind::EffectExecution {
                    source: id, controller: player,
                });
            let mut ctx = ironsmith::effects::EffectContext::new(id, player, dm)
                .with_provenance(root);
            let outcome = ironsmith::effects::EffectExecutor::execute(&effect, &mut self.game, &mut ctx)
                .map_err(ForceFaceUpError::Execution)?;
            if dm.awaiting_choice() { return Err(ForceFaceUpError::PendingChoice); }
            // The face-up instruction reports the objects it turned face up;
            // a count outcome is the legacy summary of the same result.
            let turned = match outcome.explicit_objects() {
                Some(objects) => objects == [id],
                None => outcome.as_count() == Some(1),
            };
            if !turned { return Err(ForceFaceUpError::NotTurnedFaceUp); }
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut self.game, &mut self.trigger_queue)
                .map_err(ForceFaceUpError::Execution)?;
            ironsmith::put_triggers_on_stack(&mut self.game, &mut self.trigger_queue)
                .map_err(|error| ForceFaceUpError::TriggerStack(format!("{error:?}")))?;
            Ok(())
        })();
        if result.is_err() {
            self.restore_execution_replay_checkpoint(&checkpoint,
                matches!(result, Err(ForceFaceUpError::PendingChoice)));
        }
        result
    }

    /// Native and JS callers run the same fallible JSON snapshot operation.
    fn snapshot_json_for_host(&mut self) -> Result<String, SnapshotJsonError> {
        if let Some(error) = self.game.verified_hidden_library_epoch_error() {
            return Err(SnapshotJsonError::HiddenLibraryEpoch(error));
        }
        self.prepare_snapshot_continuous_state()
            .map_err(SnapshotJsonError::ContinuousDiscovery)?;
        self.refresh_priority_affordability_display().map_err(SnapshotJsonError::PriorityEligibility)?;
        let mana_payment_view = self.current_mana_payment_view_checked().map_err(SnapshotJsonError::PaymentAnalysis)?;
        self.cached_snapshot = None;
        let pending_cast_stack_id = self
            .priority_state
            .pending_cast
            .as_ref()
            .map(|p| p.stack_id);
        let cancelable = self.is_cancelable();
        let undo_land_stable_id = self.visible_undo_land_stable_id(cancelable);
        self.snapshot_serial = self.snapshot_serial.saturating_add(1);
        let snapshot_id = self.snapshot_serial;
        let battlefield_transitions =
            battlefield_transition_snapshots(self.game.take_ui_battlefield_transitions());
        let mut snap = GameSnapshot::from_game_with_object_view_cache_during_action(
            self.pending_decision_game.as_deref().unwrap_or(&self.game),
            self.perspective,
            self.pending_decision.as_ref(),
            mana_payment_view,
            self.game_over.as_ref(),
            pending_cast_stack_id,
            self.active_resolving_stack_object.clone(),
            battlefield_transitions,
            self.active_viewed_cards.as_ref(),
            &self.active_audit_viewed_cards,
            cancelable,
            undo_land_stable_id,
            snapshot_id,
            &self.snapshot_object_view_cache,
            self.static_library_top_visibility_window(),
        );
        self.include_payment_disclosure_views(&mut snap);
        self.withhold_undraftable_turn_ups(snap.decision.as_mut());
        self.apply_hidden_card_memory(&mut snap);
        snap.duel_ai_seat = self.duel_ai.as_ref().map(|ai| ai.0);
        snap.priority_policies = self.priority_policy_views();
        snap.pass_intents = self.pass_intents.keys().copied().collect();
        snap.sticker_sheets = self.sticker_sheet_views();
        snap.loop_shortcut = self
            .loop_shortcut_view()
            .and_then(|view| serde_json::to_value(view).ok());
        self.refresh_loop_offer();
        snap.loop_offer = self
            .loop_offer_view()
            .and_then(|view| serde_json::to_value(view).ok());
        snap.combat_damage_step = combat_damage_step_for_runner(self.runner.as_ref());
        snap.crypto_requirements = self.last_crypto_requirements.clone();
        insert_pending_stack_object_snapshots(&mut snap, self.pending_trigger_stack_objects());
        serde_json::to_string_pretty(&snap)
            .map_err(SnapshotJsonError::JsonEncoding)
    }

    fn probe_legend_rule_choice_live(&mut self, keep_id: ObjectId, legend_group: &[ObjectId])
        -> Result<Option<DecisionContext>, String> {
        let probe_checkpoint = self.capture_replay_checkpoint();
        let mut legend_dm = WasmReplayDecisionMaker::new(&[]);
        let result = ironsmith::rules::state_based::apply_legend_rule_choice_from_group_with_decision_maker(
            &mut self.game, keep_id, legend_group, &mut legend_dm,
        );
        let (pending, _, _, _) = legend_dm.finish();
        if result.is_err() || pending.is_some() {
            self.restore_execution_replay_checkpoint(&probe_checkpoint, result.is_ok() && pending.is_some());
        }
        result.map_err(|error| error.to_string())?;
        Ok(pending)
    }
}

// Manual placement is a transaction requiring an original arrival. A
// prevented/replaced/non-applicable original is an explicit rejected request;
// the enclosing replay checkpoint restores all prepared and committed work.
fn manual_entry_original(
    receipt: &ironsmith::game_state::EntryCommitResult,
    dm: &dyn DecisionMaker,
) -> Result<ironsmith::game_state::EntersResult, String> {
    use ironsmith::events::processing::EventOutcome;
    if receipt.pending || dm.awaiting_choice() {
        return Err("battlefield entry is awaiting a choice".to_owned());
    }
    match &receipt.original {
        EventOutcome::Proceed(result) => Ok(result.clone()),
        EventOutcome::Prevented => Err("battlefield entry was prevented by replacement effect".to_owned()),
        EventOutcome::Replaced => Err("manual battlefield addition was replaced; no original arrival exists".to_owned()),
        EventOutcome::NotApplicable => Err("manual battlefield addition has no applicable original entry".to_owned()),
    }
}

// Capture the arrival before other entry instructions can change the board.
fn observe_session_entry(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    entry: &ironsmith::game_state::EntersResult,
    from: Zone,
    dm: &mut dyn DecisionMaker,
) -> Result<(), String> {
    let provenance = game
        .provenance_graph_mut()
        .alloc_root_event(ironsmith::events::EventKind::EnterBattlefield);
    let mut event = ironsmith::effects::zones::battlefield_entry_observation(
        game,
        entry.new_id,
        from,
        entry.enters_tapped,
        provenance,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    game.freeze_completed_entry_events(std::iter::once(&mut event))
        .map_err(|error| error.to_string())?;
    game.queue_trigger_event(provenance, event);
    ironsmith::game_loop::try_drain_pending_trigger_events(game, trigger_queue)
        .map_err(|error| error.to_string())?;
    ironsmith::game_loop::handle_saga_enters_battlefield(game, entry.new_id, trigger_queue, dm)
        .map_err(|error| error.to_string())
}

// All original entry metadata and bookkeeping is finished before its added
// instructions run. Use the shared zone receipt executor so actual arrivals,
// event context, source snapshots and replacement history remain bound.
fn finish_manual_entry_receipt(
    game: &mut GameState,
    original_object: ObjectId,
    controller: PlayerId,
    receipt: ironsmith::game_state::EntryCommitResult,
    dm: &mut dyn DecisionMaker,
) -> Result<(), String> {
    use ironsmith::events::processing::{EventOutcome, PreparedEventOutcome};
    use ironsmith::effects::zones::AppliedZoneChange;
    if receipt.pending || dm.awaiting_choice() {
        return Err("battlefield entry is awaiting a choice".to_owned());
    }
    let original = match receipt.original {
        EventOutcome::Proceed(entry) => {
            let zone = game.object(entry.new_id).map(|object| object.zone)
                .ok_or_else(|| "manual entry lost its original arrival before additions".to_owned())?;
            EventOutcome::Proceed(AppliedZoneChange {
                final_zone: zone, new_object_id: Some(entry.new_id), new_object_ids: vec![entry.new_id],
            })
        }
        EventOutcome::Prevented => EventOutcome::Prevented,
        EventOutcome::Replaced => EventOutcome::Replaced,
        EventOutcome::NotApplicable => EventOutcome::NotApplicable,
    };
    let mut ctx = ironsmith::effects::EffectContext::new(original_object, controller, dm);
    if let Some(program) = receipt.programs.first() {
        ctx.provenance = program.context.event.provenance();
    }
    let outcome = ironsmith::effects::zones::finish_zone_change_receipts(game, &mut ctx,
        ironsmith::effect::EffectOutcome::resolved(),
        vec![(original_object, PreparedEventOutcome { original, programs: receipt.programs })],
    ).map_err(|error| error.to_string())?;
    if ctx.decision_maker.awaiting_choice() {
        return Err("battlefield entry addition is awaiting a choice".to_owned());
    }
    for event in outcome.events { game.queue_trigger_event(event.provenance(), event); }
    Ok(())
}

#[cfg(test)]
impl WasmGame {
    pub(super) fn legend_probe_for_test(&mut self, keep: ObjectId, group: &[ObjectId])
        -> Result<Option<DecisionContext>, String> {
        self.probe_legend_rule_choice_live(keep, group)
    }
    pub(super) fn manual_entry_with_dm_for_test(&mut self, player: PlayerId,
        definition: &CardDefinition, zone: Zone, skip_triggers: bool,
        dm: &mut impl DecisionMaker) -> Result<u64, String> {
        self.add_card_to_zone_with_dm(player, definition, zone, skip_triggers, dm)
    }
    pub(super) fn manual_entry_undo_for_test(&mut self, definition: &CardDefinition,
        player: PlayerId, zone: Zone) -> Result<ObjectId, JsValue> {
        self.add_definition_to_zone_with_triggers(definition, player, zone, false)
    }
}

#[wasm_bindgen(start)]
pub fn wasm_start() {
    console_error_panic_hook::set_once();
}

fn public_identity_after_hidden_position_reveal(
    info: &ironsmith::game_state::HiddenCardInfo,
    input_position: u16,
    input_position_commitment: Option<&str>,
) -> (Option<u16>, Option<String>) {
    let previous_public_slot = info.public_slot.unwrap_or(info.slot);
    let previous_public_commitment = info
        .public_commitment
        .clone()
        .unwrap_or_else(|| info.commitment.clone());
    let incoming_public_commitment = input_position_commitment
        .map(str::to_string)
        .unwrap_or_else(|| info.commitment.clone());
    let has_existing_public_identity =
        info.public_slot.is_some() || info.public_commitment.is_some();
    let preserve_existing_public_identity = has_existing_public_identity
        && (previous_public_slot != input_position
            || previous_public_commitment != incoming_public_commitment);

    if preserve_existing_public_identity {
        (Some(previous_public_slot), Some(previous_public_commitment))
    } else {
        (Some(input_position), Some(incoming_public_commitment))
    }
}

fn hidden_position_continuation_target<'a, I>(
    hidden_cards: I,
    owner: ironsmith::ids::PlayerId,
    position: u16,
    position_commitment: Option<&str>,
) -> Option<(ironsmith::ids::ObjectId, ironsmith::zone::Zone)>
where
    I: IntoIterator<
        Item = (
            &'a ironsmith::ids::ObjectId,
            &'a ironsmith::game_state::HiddenCardInfo,
        ),
    >,
{
    let commitment = position_commitment.filter(|value| !value.is_empty());
    hidden_cards.into_iter().find_map(|(object_id, info)| {
        if info.owner != owner {
            return None;
        }
        if let Some(commitment) = commitment {
            let matches_commitment = info.commitment == commitment
                || info.public_commitment.as_deref() == Some(commitment);
            if !matches_commitment {
                return None;
            }
        }
        let matches_position = info.public_slot == Some(position)
            || (info.public_slot.is_none() && info.slot == position)
            || commitment.is_some_and(|value| info.public_commitment.as_deref() == Some(value));
        matches_position.then_some((*object_id, info.zone))
    })
}

fn hidden_position_reveal_commitment_matches(
    info: &ironsmith::game_state::HiddenCardInfo,
    position_commitment: Option<&str>,
) -> bool {
    position_commitment.is_none_or(|commitment| {
        info.commitment == commitment || info.public_commitment.as_deref() == Some(commitment)
    })
}

fn hidden_position_reveal_position_matches(
    info: &ironsmith::game_state::HiddenCardInfo,
    position: u16,
    position_commitment: Option<&str>,
) -> bool {
    if let Some(commitment) = position_commitment {
        let matches_commitment =
            info.commitment == commitment || info.public_commitment.as_deref() == Some(commitment);
        let matches_position_number = info.slot == position || info.public_slot == Some(position);
        return matches_commitment
            && (matches_position_number || info.public_commitment.as_deref() == Some(commitment));
    }
    info.slot == position || info.public_slot == Some(position)
}

fn hidden_commitment_is_ziffle_position(commitment: &str) -> bool {
    commitment.starts_with("ziffle:")
}

/// An original deck slot identifies exactly one physical card. Once some other
/// object of the same owner is bound to `slot` by its deck commitment (a
/// revealed or slot-identified hidden card), no reveal may bind a second
/// object to it: that would let an owner relabel an unrelated hidden card as
/// an already-accounted-for (or never-drawn) committed card.
fn hidden_original_slot_claimed_by_other_object<'a, I>(
    hidden_cards: I,
    owner: ironsmith::ids::PlayerId,
    target: ironsmith::ids::ObjectId,
    slot: u16,
) -> bool
where
    I: IntoIterator<
        Item = (
            &'a ironsmith::ids::ObjectId,
            &'a ironsmith::game_state::HiddenCardInfo,
        ),
    >,
{
    hidden_cards.into_iter().any(|(object_id, info)| {
        *object_id != target
            && info.owner == owner
            && info.slot == slot
            && !info.commitment.is_empty()
            && !hidden_commitment_is_ziffle_position(&info.commitment)
    })
}

fn replay_can_apply_legend_rule_choice_live(root: &ReplayRoot, ctx: &DecisionContext) -> bool {
    let ReplayRoot::Advance = root else {
        return false;
    };
    let DecisionContext::SelectObjects(objects) = ctx else {
        return false;
    };
    objects.source.is_none()
        && objects.min == 1
        && objects.max == Some(1)
        && !objects.allow_partial_completion
        && objects
            .description
            .to_ascii_lowercase()
            .contains("legend rule")
}

fn zone_from_ui_name(zone_name: &str) -> Result<Zone, String> {
    match zone_name.trim().to_lowercase().as_str() {
        "hand" => Ok(Zone::Hand),
        "battlefield" => Ok(Zone::Battlefield),
        "graveyard" => Ok(Zone::Graveyard),
        "exile" => Ok(Zone::Exile),
        "library" => Ok(Zone::Library),
        "command" => Ok(Zone::Command),
        "sideboard" | "outside_game" | "outside the game" => Ok(Zone::OutsideGame),
        other => Err(format!("unknown zone: {other}")),
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VerifiedHiddenLibraryEpochInput {
    owner: u8,
    deck_hash: String,
    count: usize,
    #[serde(default)]
    random_count_before: Option<u64>,
    #[serde(default)]
    expected_inputs: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VerifiedHiddenLibraryPositionInput {
    owner: u8,
    deck_hash: String,
    position: u16,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PendingVerifiedHiddenLibraryPositionMetadata {
    owner: u8,
    zone: &'static str,
    slot: u16,
    commitment: String,
    public_slot: u16,
    public_commitment: String,
    origin_slot: u16,
    origin_commitment: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VerifiedHiddenLibraryOpeningInput {
    owner: u8,
    deck_hash: String,
    position: u16,
    card_name: String,
    #[serde(default)]
    original_slot: Option<u16>,
    #[serde(default)]
    commitment: Option<String>,
}

// Compile Card's counter showcase uses the same engine counter types as real
// gameplay, but needs a small adapter because its payload is UI-facing text.
// This is deliberately kept at the WASM boundary; normal card rules still
// decide when counters are created during a game.
fn counter_type_from_preview_name(raw_name: &str) -> ironsmith::object::CounterType {
    let normalized = raw_name.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "+1/+1" | "plus one plus one" => ironsmith::object::CounterType::PlusOnePlusOne,
        "-1/-1" | "minus one minus one" => ironsmith::object::CounterType::MinusOneMinusOne,
        "loyalty" => ironsmith::object::CounterType::Loyalty,
        "charge" => ironsmith::object::CounterType::Charge,
        "storage" => ironsmith::object::CounterType::Storage,
        "time" => ironsmith::object::CounterType::Time,
        "stun" => ironsmith::object::CounterType::Stun,
        "lore" => ironsmith::object::CounterType::Lore,
        // Every other modeled kind ("luck", "ice", "level", ...) by its
        // variant name; a fixture "luck" counter must be the Luck counter
        // Gemstone Caverns reads, not an unrelated named counter.
        _ => {
            let variant: String = normalized
                .split(|character: char| character.is_whitespace() || character == '_')
                .filter(|word| !word.is_empty())
                .map(|word| {
                    let mut characters = word.chars();
                    characters.next().map_or_else(String::new, |first| {
                        first.to_ascii_uppercase().to_string() + characters.as_str()
                    })
                })
                .collect();
            serde_json::from_value::<ironsmith::object::CounterType>(serde_json::Value::String(
                variant,
            ))
            .unwrap_or_else(|_| ironsmith::object::CounterType::Named(normalized.into()))
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeckColorNoteIssue {
    card_name: String,
    error: String,
}

struct ValidatedHiddenPositionReveal {
    input: RevealHiddenPositionInput,
    owner: PlayerId,
    object_id: ObjectId,
    updated_info: ironsmith::game_state::HiddenCardInfo,
    definition: CardDefinition,
}

#[cfg(test)]
mod dispatch_tests {
    use super::*;

    #[cfg(feature = "dynamic-compile")]
    #[test]
    fn baked_builtin_dungeons_match_source_and_initialize_default_games_once() {
        let _id_counter_guard = crate::test_id_counter_guard();
        // This parity check rewinds process-wide ID counters. Other tests can
        // allocate cards without the replay lock, so run it in an isolated harness.
        #[cfg(not(target_arch = "wasm32"))]
        if std::env::var_os("IRONSMITH_DUNGEON_PARITY_CHILD").is_none() {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("baked_builtin_dungeons_match_source_and_initialize_default_games_once")
                .env("IRONSMITH_DUNGEON_PARITY_CHILD", "1")
                .output().unwrap();
            assert!(result.status.success(), "{}{}", String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr));
            assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
            return;
        }
        // Separately constructed static abilities intentionally get fresh local
        // occurrence IDs. Compare their alias pattern, not global allocation
        // serials; card identities below must still match exactly.
        fn occurrence_shape(mut text: &str) -> String {
            let mut ordinals = std::collections::HashMap::new();
            let mut result = String::new();
            let prefix = "StaticAbilityInstanceId(";
            while let Some(start) = text.find(prefix) {
                result.push_str(&text[..start]);
                text = &text[start + prefix.len()..];
                let end = text.find(')').expect("static identity debug terminator");
                let next = ordinals.len();
                let ordinal = *ordinals.entry(text[..end].to_owned()).or_insert(next);
                result.push_str(&format!("StaticAbilityInstanceId({ordinal})"));
                text = &text[end + 1..];
            }
            result.push_str(text);
            result
        }
        let sources: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"), "/../ironsmith-card-source/data/dungeons.json"
        ))).unwrap();
        let artifacts: Vec<BakedBuiltinDungeon> = serde_json::from_str(include_str!(concat!(
            env!("OUT_DIR"), "/builtin_dungeon_artifacts.json"
        ))).unwrap();
        let sources = sources["dungeons"].as_array().unwrap();
        assert!(!sources.is_empty());
        assert_eq!(artifacts.len(), sources.len());
        let _first = WasmGame::new();
        let mut installed = Vec::new();
        for source in sources {
            let name = source["name"].as_str().unwrap();
            let text = format!("Type: {}\n{}", source["type_line"].as_str().unwrap(), source["oracle_text"].as_str().unwrap());
            let counters_before = snapshot_id_counters();
            let compiled = ironsmith_dynamic_compile::compile_to_runtime_definition(name, text, false).unwrap();
            let compiled_counters = snapshot_id_counters();
            restore_id_counters(counters_before);
            let artifact = artifacts.iter().find(|entry| entry.artifact.card.name == name).unwrap();
            let baked = WasmGame::materialize_baked_builtin_dungeon(artifact).unwrap();
            let baked_counters = snapshot_id_counters();
            assert_eq!((compiled_counters.player, compiled_counters.object, compiled_counters.card),
                (baked_counters.player, baked_counters.object, baked_counters.card), "builtin ID allocation parity for {name}");
            assert_eq!(baked.card.id, compiled.card.id, "builtin definition identity for {name}");
            assert_eq!(baked.canonical_text, compiled.canonical_text);
            let expected = ironsmith::dungeon::DungeonDefinition::from_card_definition(&compiled).unwrap();
            let rebased = ironsmith::dungeon::DungeonDefinition::from_card_definition(&baked).unwrap();
            assert_eq!(occurrence_shape(&format!("{rebased:?}")), occurrence_shape(&format!("{expected:?}")), "rebased source/effect identity parity for {name}");
            let actual = ironsmith::dungeon::lookup_dungeon(name).expect("default constructor provides every builtin dungeon");
            assert_eq!(actual.entry_restriction, expected.entry_restriction);
            assert_eq!(actual.rooms.len(), expected.rooms.len());
            for (actual_room, expected_room) in actual.rooms.iter().zip(&expected.rooms) {
                assert_eq!(actual_room.name, expected_room.name);
                assert_eq!(actual_room.leads_to, expected_room.leads_to);
            }
            assert!(ironsmith::dungeon::venture_dungeon_names(expected.entry_restriction.as_deref()).contains(&name.to_owned()));
            installed.push((name.to_owned(), actual));
        }
        let _second = WasmGame::new();
        for (name, original) in installed {
            assert!(std::sync::Arc::ptr_eq(&original, &ironsmith::dungeon::lookup_dungeon(&name).unwrap()),
                "a second constructor must not rematerialize or replace the builtin catalog");
        }
    }

    #[test]
    fn verified_library_epoch_is_installed_into_nested_replay_checkpoints() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
        let owner = PlayerId::from_index(0);
        let id = wasm.game.create_hidden_card_placeholder(owner, Zone::Library, 0, "ziffle:before:0".into());
        let checkpoint = wasm.capture_replay_checkpoint();
        wasm.pending_replay_action = Some(PendingReplayAction {
            checkpoint: checkpoint.clone(), root: ReplayRoot::Advance, nested_answers: Vec::new(),
        });
        wasm.pending_live_continuation = Some(LivePriorityContinuation {
            checkpoint: checkpoint.clone(),
            root: PendingPriorityContinuation::ApplyDecisionContext(DecisionContext::SelectOptions(
                ironsmith::decisions::context::SelectOptionsContext::new(
                    owner, Some(id), "Pending shuffle", Vec::new(), 0, 0,
                ),
            )),
            answers: Vec::new(), speculative_progress: Some(GameProgress::Continue),
        });
        wasm.pending_action_checkpoint = Some(checkpoint.clone());
        wasm.priority_epoch_checkpoint = Some(checkpoint);
        wasm.queue_verified_hidden_library_epoch_input(VerifiedHiddenLibraryEpochInput {
            owner: 0, deck_hash: "after".into(), count: 1, random_count_before: Some(0),
            expected_inputs: Some(vec!["ziffle:before:0".into()]),
        }).unwrap();
        assert!(wasm.pending_live_continuation.as_ref().unwrap().speculative_progress.is_none());
        let mut games = vec![wasm.game.clone(),
            (*wasm.pending_replay_action.as_ref().unwrap().checkpoint.game).clone(),
            (*wasm.pending_live_continuation.as_ref().unwrap().checkpoint.game).clone(),
            (*wasm.pending_action_checkpoint.as_ref().unwrap().game).clone(),
            (*wasm.priority_epoch_checkpoint.as_ref().unwrap().game).clone()];
        for game in &mut games {
            game.shuffle_player_library(owner);
            assert!(game.verified_hidden_library_epoch_error().is_none());
            let new_id = game.player(owner).unwrap().library[0];
            assert_ne!(new_id, id);
            assert_eq!(game.hidden_card_info(new_id).unwrap().commitment, "ziffle:after:0");
        }
        assert!(games.windows(2).all(|pair| pair[0].player(owner).unwrap().library == pair[1].player(owner).unwrap().library));
    }

    #[test]
    fn verified_library_epoch_public_opening_is_authenticated_before_post_shuffle_move() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
        let owner = PlayerId::from_index(0);
        for slot in 0..3 {
            wasm.game.create_hidden_card_placeholder(owner, Zone::Library, slot, format!("ziffle:old:{slot}"));
        }
        wasm.queue_verified_hidden_library_epoch_input(VerifiedHiddenLibraryEpochInput {
            owner: 0, deck_hash: "future".into(), count: 3, random_count_before: Some(0),
            expected_inputs: Some((0..3).map(|slot| format!("ziffle:old:{slot}")).collect()),
        }).unwrap();
        let position = VerifiedHiddenLibraryPositionInput { owner: 0, deck_hash: "future".into(), position: 2 };
        let metadata = wasm.pending_verified_hidden_library_position_metadata(&position).unwrap();
        assert_eq!(metadata.origin_commitment, "ziffle:future:2");
        assert!(wasm.pending_verified_hidden_library_position_metadata(&VerifiedHiddenLibraryPositionInput {
            owner: 1, ..position.clone()
        }).is_none());
        assert!(wasm.pending_verified_hidden_library_position_metadata(&VerifiedHiddenLibraryPositionInput {
            position: 3, ..position.clone()
        }).is_none());
        wasm.queue_verified_hidden_library_opening_input(VerifiedHiddenLibraryOpeningInput {
            owner: 0, deck_hash: "future".into(), position: 2, card_name: "Mountain".into(),
            original_slot: Some(7), commitment: Some("manifest:7".into()),
        }).unwrap();
        assert!(wasm.queue_verified_hidden_library_opening_input(VerifiedHiddenLibraryOpeningInput {
            owner: 0, deck_hash: "future".into(), position: 2, card_name: "Island".into(),
            original_slot: Some(7), commitment: Some("manifest:7".into()),
        }).unwrap_err().contains("conflicting public opening"));
        wasm.game.shuffle_player_library(owner);
        assert!(wasm.pending_verified_hidden_library_position_metadata(&position).is_none(), "consumed epochs cannot authorize future openings");
        let library = wasm.game.player(owner).unwrap().library.to_vec();
        assert!(wasm.game.is_hidden_card_placeholder(library[0]));
        assert!(wasm.game.is_hidden_card_placeholder(library[1]));
        assert_eq!(wasm.game.object(library[2]).unwrap().name, "Mountain");
        let info = wasm.game.hidden_card_info(library[2]).unwrap();
        assert_eq!(info.slot, 7);
        assert_eq!(info.commitment, "manifest:7");
        assert_eq!(info.origin_slot, Some(2));
        assert_eq!(info.origin_commitment.as_deref(), Some("ziffle:future:2"));
        assert_eq!(info.public_commitment.as_deref(), Some("ziffle:future:2"));
        let milled = wasm.game.move_object_by_game_rule(library[2], Zone::Graveyard).unwrap();
        assert_eq!(wasm.game.object(milled).unwrap().name, "Mountain");
    }

    #[test]
    fn verified_library_epoch_private_draw_reveal_survives_a_pre_shuffle_continuation() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
        let owner = PlayerId::from_index(0);
        for slot in 0..3 {
            wasm.game.create_hidden_card_placeholder(owner, Zone::Library, slot, format!("ziffle:old:{slot}"));
        }
        wasm.queue_verified_hidden_library_epoch_input(VerifiedHiddenLibraryEpochInput {
            owner: 0, deck_hash: "replay".into(), count: 3, random_count_before: Some(0), expected_inputs: None,
        }).unwrap();
        let checkpoint = wasm.capture_replay_checkpoint();
        wasm.pending_live_continuation = Some(LivePriorityContinuation {
            checkpoint: checkpoint.clone(),
            root: PendingPriorityContinuation::ApplyDecisionContext(DecisionContext::SelectOptions(
                ironsmith::decisions::context::SelectOptionsContext::new(owner, None, "After drawing", Vec::new(), 0, 0),
            )), answers: Vec::new(), speculative_progress: None,
        });
        wasm.pending_replay_action = Some(PendingReplayAction {
            checkpoint, root: ReplayRoot::Advance, nested_answers: Vec::new(),
        });
        wasm.game.shuffle_player_library(owner);
        let drawn = wasm.game.draw_cards(owner, 1)[0];
        let input = RevealHiddenPositionInput {
            owner: 0, object_id: Some(drawn.0), position: 2, original_slot: 7, card_name: "Mountain".into(),
            position_commitment: Some("ziffle:replay:2".into()), commitment: Some("manifest:7".into()),
            recompute_decision: false,
        };
        let reveal = wasm.validate_hidden_position_reveal(&input).unwrap();
        wasm.apply_validated_hidden_position_reveal(&reveal).unwrap();
        let mut games = [
            (*wasm.pending_live_continuation.as_ref().unwrap().checkpoint.game).clone(),
            (*wasm.pending_replay_action.as_ref().unwrap().checkpoint.game).clone(),
        ];
        for game in &mut games {
            game.shuffle_player_library(owner);
            let top = *game.player(owner).unwrap().library.last().unwrap();
            assert!(game.is_hidden_card_placeholder(top));
            let redrawn = game.draw_cards(owner, 1)[0];
            assert_eq!(redrawn, drawn);
            assert_eq!(game.object(redrawn).unwrap().name, "Mountain");
            assert_eq!(game.hidden_card_info(redrawn).unwrap().origin_commitment.as_deref(), Some("ziffle:replay:2"));
        }
    }

    #[test]
    fn an_ordinary_draw_stays_open_in_its_prompt_and_after_the_answer_replays_it() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
        let owner = PlayerId::from_index(0);
        for slot in 0..3 {
            wasm.game.create_hidden_card_placeholder(owner, Zone::Library, slot, format!("ziffle:deck:{slot}"));
        }
        let checkpoint = wasm.capture_replay_checkpoint();
        wasm.pending_replay_action = Some(PendingReplayAction {
            checkpoint, root: ReplayRoot::Advance, nested_answers: Vec::new(),
        });
        // The prompt that follows the draw shows it; the match has not drawn yet.
        let mut view = wasm.game.clone();
        let drawn = view.draw_cards(owner, 1)[0];
        wasm.pending_decision_game = Some(Box::new(view));
        let reveal = wasm.validate_hidden_position_reveal(&RevealHiddenPositionInput {
            owner: 0, object_id: Some(drawn.0), position: 2, original_slot: 7, card_name: "Mountain".into(),
            position_commitment: Some("ziffle:deck:2".into()), commitment: Some("manifest:7".into()),
            recompute_decision: false,
        }).unwrap();
        wasm.apply_validated_hidden_position_reveal(&reveal).unwrap();
        let view = wasm.pending_decision_game.as_deref().unwrap();
        assert_eq!(view.object(drawn).unwrap().name, "Mountain");
        assert_eq!(view.hidden_card_info(drawn).unwrap().zone, Zone::Hand);
        assert_eq!(wasm.hidden_card_opening_export(drawn).unwrap().card, "Mountain");
        let mut replayed = (*wasm.pending_replay_action.as_ref().unwrap().checkpoint.game).clone();
        let redrawn = replayed.draw_cards(owner, 1)[0];
        assert_eq!(replayed.object(redrawn).unwrap().name, "Mountain");
        assert_eq!(replayed.hidden_card_info(redrawn).unwrap().zone, Zone::Hand);
    }

    #[test]
    fn known_hidden_reveal_preserves_physical_identity_and_current_characteristics() {
        let _id_counter_guard = crate::test_id_counter_guard();
        for (printed_name, current_name, copies) in [
            ("Clone", "Grizzly Bears", true),
            ("Bala Ged Recovery", "Bala Ged Sanctuary", false),
            ("Bonecrusher Giant", "Stomp", false),
            ("Delver of Secrets", "Insectile Aberration", false),
        ] {
            let mut wasm = WasmGame::new();
            wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
            wasm.ensure_card_definitions_loaded([printed_name, current_name]);
            let printed = wasm.find_card_definition(printed_name).unwrap().clone();
            let current = wasm.find_card_definition(current_name).unwrap().clone();
            let owner = PlayerId::from_index(0);
            let id = wasm.game.create_hidden_card_placeholder(
                owner, Zone::Battlefield, 3, "ziffle:identity:3".to_string(),
            );
            wasm.game.reveal_hidden_card_with_definition(id, &printed).unwrap();
            if copies {
                let source = Object::from_card_definition(
                    ObjectId::from_raw(900_000), &current, owner, Zone::Battlefield,
                );
                wasm.game.object_mut(id).unwrap().capture_enters_as_copy_restore_state();
                wasm.game.object_mut(id).unwrap().copy_copiable_values_from(&source);
            } else {
                wasm.game.object_mut(id).unwrap().apply_definition_face(&current);
            }
            assert_eq!(wasm.game.object(id).unwrap().card, Some(printed.card.id));
            let exported = wasm.hidden_card_opening_export(id).unwrap();
            assert_eq!(exported.card, printed_name, "opening must identify the physical {printed_name}");

            wasm.pending_live_continuation = Some(LivePriorityContinuation {
                checkpoint: wasm.capture_replay_checkpoint(),
                root: PendingPriorityContinuation::ApplyDecisionContext(DecisionContext::SelectOptions(
                    ironsmith::decisions::context::SelectOptionsContext::new(
                        owner, Some(id), "Pending effect choice", Vec::new(), 0, 0,
                    ),
                )),
                answers: Vec::new(),
                speculative_progress: None,
            });
            let input = RevealHiddenPositionInput {
                owner: 0,
                object_id: Some(id.0),
                position: 3,
                original_slot: 7,
                card_name: printed_name.to_string(),
                position_commitment: Some("ziffle:identity:3".to_string()),
                commitment: Some("private-slot-7".to_string()),
                recompute_decision: false,
            };
            let reveal = wasm.validate_hidden_position_reveal(&input).unwrap();
            wasm.apply_validated_hidden_position_reveal(&reveal).unwrap();
            wasm.reveal_hidden_card_in_live_continuation_checkpoint(
                owner, &[7], &["private-slot-7".to_string()], &printed,
            );
            for game in [&wasm.game, &wasm.pending_live_continuation.as_ref().unwrap().checkpoint.game] {
                let object = game.object(id).unwrap();
                assert_eq!(object.name, current_name, "repeat opening must preserve {current_name}");
                assert_eq!(object.card, Some(printed.card.id));
                assert_eq!(game.hidden_card_info(id).unwrap().origin_slot, Some(3));
                assert_eq!(game.hidden_card_info(id).unwrap().public_slot, Some(3));
            }
        }
    }

    #[test]
    fn known_hidden_reveal_does_not_replenish_loyalty_or_accept_another_card() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        wasm.ensure_card_definitions_loaded(["Jace, the Mind Sculptor", "Lightning Bolt"]);
        let jace = wasm.find_card_definition("Jace, the Mind Sculptor").unwrap().clone();
        let bolt = wasm.find_card_definition("Lightning Bolt").unwrap().clone();
        let id = wasm.game.create_hidden_card_placeholder(
            PlayerId::from_index(0), Zone::Battlefield, 3, "ziffle:identity:3".to_string(),
        );
        wasm.game.reveal_hidden_card_with_definition(id, &jace).unwrap();
        wasm.game.object_mut(id).unwrap().remove_counters(ironsmith::object::CounterType::Loyalty, 1);
        let loyalty = wasm.game.object(id).unwrap().loyalty();
        assert!(loyalty.is_some());
        wasm.game.reveal_hidden_card_with_definition(id, &jace).unwrap();
        assert_eq!(wasm.game.object(id).unwrap().loyalty(), loyalty);
        assert!(wasm.game.reveal_hidden_card_with_definition(id, &bolt).is_none());
        assert_eq!(wasm.game.object(id).unwrap().card, Some(jace.card.id));
        assert_eq!(wasm.game.object(id).unwrap().name, "Jace, the Mind Sculptor");
    }

    #[test]
    fn hidden_openings_follow_both_physical_cards_in_a_mutated_permanent() {
        let _id_counter_guard = crate::test_id_counter_guard();
        for mutator_on_top in [true, false] {
            let mut wasm = WasmGame::new();
            wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
            wasm.ensure_card_definitions_loaded(["Grizzly Bears", "Cloudpiercer"]);
            let owner = PlayerId::from_index(0);
            let host = wasm.game.create_hidden_card_placeholder(owner, Zone::Battlefield, 3, "ziffle:merge:3".into());
            wasm.game.set_face_down(host);
            let incoming = wasm.game.create_hidden_card_placeholder(owner, Zone::Stack, 4, "ziffle:merge:4".into());
            let mutator = wasm.find_card_definition("Cloudpiercer").unwrap().clone();
            wasm.game.reveal_hidden_card_with_definition(incoming, &mutator).unwrap();
            wasm.game.merge_mutating_creature_spell(incoming, host, mutator_on_top).unwrap();
            assert!(wasm.game.is_hidden_card_placeholder(host));
            assert!(!wasm.hidden_object_viewable_by(host.0, 1));
            assert!(wasm.hidden_object_viewable_by(incoming.0, 1));
            let input = RevealHiddenPositionInput {
                owner: 0, object_id: None, position: 3, original_slot: 3, card_name: "Grizzly Bears".into(),
                position_commitment: Some("ziffle:merge:3".into()), commitment: Some("private-slot-3".into()),
                recompute_decision: false,
            };
            let reveal = wasm.validate_hidden_position_reveal(&input).unwrap();
            wasm.apply_validated_hidden_position_reveal(&reveal).unwrap();
            assert_eq!(wasm.hidden_card_opening_export(host).unwrap().card, "Grizzly Bears");
            assert_eq!(wasm.hidden_card_opening_export(incoming).unwrap().card, "Cloudpiercer");
            let state = wasm.hidden_card_state();
            for (id, expected) in [(host, "Grizzly Bears"), (incoming, "Cloudpiercer")] {
                assert_eq!(wasm.committed_hidden_metadata(id).unwrap().zone, "battlefield");
                let object = state["objects"].as_array().unwrap().iter().find(|o| o["id"] == id.0).unwrap();
                assert_eq!(object["originalCardName"], expected);
            }
        }
    }

    #[test]
    fn known_hidden_reveal_keeps_face_down_characteristics_after_initial_hydration() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        wasm.ensure_card_definitions_loaded(["Grizzly Bears"]);
        let definition = wasm.find_card_definition("Grizzly Bears").unwrap().clone();
        let id = wasm.game.create_hidden_card_placeholder(
            PlayerId::from_index(0), Zone::Battlefield, 3, "ziffle:identity:3".to_string(),
        );
        wasm.game.object_mut(id).unwrap().apply_face_down_cast_overlay();
        let face_down_name = wasm.game.object(id).unwrap().name.clone();
        for _ in 0..2 {
            wasm.game.reveal_hidden_card_with_definition(id, &definition).unwrap();
            let object = wasm.game.object(id).unwrap();
            assert_eq!(object.name, face_down_name);
            assert!(object.face_down_cast_state.is_some());
            assert_eq!(object.identity_name().as_str(), "Grizzly Bears");
            assert_eq!(wasm.hidden_card_opening_export(id).unwrap().card, "Grizzly Bears");
        }
    }

    #[test]
    fn position_reveal_preserves_existing_public_hidden_identity() {
        let info = ironsmith::game_state::HiddenCardInfo {
                incarnation: Some(0),
            owner: ironsmith::ids::PlayerId::from_index(0),
            zone: ironsmith::zone::Zone::Hand,
            slot: 10,
            commitment: "ziffle:initial-deck:10".to_string(),
            origin_slot: None,
            origin_commitment: None,
            public_slot: Some(51),
            public_commitment: Some("ziffle:shuffle-deck:51".to_string()),
        };

        let (public_slot, public_commitment) =
            public_identity_after_hidden_position_reveal(&info, 10, Some("ziffle:initial-deck:10"));

        assert_eq!(public_slot, Some(51));
        assert_eq!(public_commitment.as_deref(), Some("ziffle:shuffle-deck:51"));
    }

    #[test]
    fn position_reveal_sets_public_identity_when_none_exists() {
        let info = ironsmith::game_state::HiddenCardInfo {
                incarnation: Some(0),
            owner: ironsmith::ids::PlayerId::from_index(0),
            zone: ironsmith::zone::Zone::Hand,
            slot: 10,
            commitment: "ziffle:initial-deck:10".to_string(),
            origin_slot: None,
            origin_commitment: None,
            public_slot: None,
            public_commitment: None,
        };

        let (public_slot, public_commitment) =
            public_identity_after_hidden_position_reveal(&info, 10, Some("ziffle:initial-deck:10"));

        assert_eq!(public_slot, Some(10));
        assert_eq!(public_commitment.as_deref(), Some("ziffle:initial-deck:10"));
    }

    #[test]
    fn continuation_position_reveal_ignores_original_slot_collision() {
        let owner = ironsmith::ids::PlayerId::from_index(0);
        let original_slot_object = ironsmith::ids::ObjectId::from_raw(10);
        let position_object = ironsmith::ids::ObjectId::from_raw(20);
        let hidden_cards = std::collections::HashMap::from([
            (
                original_slot_object,
                ironsmith::game_state::HiddenCardInfo {
                incarnation: Some(0),
                    owner,
                    zone: ironsmith::zone::Zone::Hand,
                    slot: 13,
                    commitment: "slot-13-private".to_string(),
                    origin_slot: None,
                    origin_commitment: None,
                    public_slot: None,
                    public_commitment: None,
                },
            ),
            (
                position_object,
                ironsmith::game_state::HiddenCardInfo {
                incarnation: Some(0),
                    owner,
                    zone: ironsmith::zone::Zone::Library,
                    slot: 6,
                    commitment: "slot-6-private".to_string(),
                    origin_slot: None,
                    origin_commitment: None,
                    public_slot: Some(24),
                    public_commitment: Some("ziffle:deck:24".to_string()),
                },
            ),
        ]);

        let target = hidden_position_continuation_target(
            hidden_cards.iter(),
            owner,
            24,
            Some("ziffle:deck:24"),
        );

        assert_eq!(
            target,
            Some((position_object, ironsmith::zone::Zone::Library))
        );
    }

    #[test]
    fn replay_advance_legend_rule_prompt_is_live_applicable() {
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);

        let alice = ironsmith::ids::PlayerId::from_index(0);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.priority_player = Some(alice);
        wasm.game.turn.phase = ironsmith::game_state::Phase::FirstMain;
        wasm.game.turn.step = None;

        let legend = ironsmith::card::CardBuilder::new(
            ironsmith::ids::CardId::from_raw(90_300),
            "Scale Probe Relic",
        )
        .supertypes(vec![ironsmith::types::Supertype::Legendary])
        .card_types(vec![ironsmith::types::CardType::Artifact])
        .build();
        let keep_id =
            wasm.game
                .create_object_from_card(&legend, alice, ironsmith::zone::Zone::Battlefield);
        wasm.game
            .create_object_from_card(&legend, alice, ironsmith::zone::Zone::Battlefield);

        let checkpoint = wasm.capture_replay_checkpoint();
        let outcome = wasm
            .execute_with_replay(&checkpoint, &ReplayRoot::Advance, &[])
            .expect("auto-advance should reach the legend-rule prompt");
        let legend_ctx = match outcome {
            ReplayOutcome::NeedsDecision(DecisionContext::SelectObjects(ctx)) => ctx,
            other => panic!("expected legend-rule select_objects prompt, got {other:?}"),
        };
        assert!(
            legend_ctx.description.contains("legend rule"),
            "prompt should be the legend-rule decision"
        );
        assert!(
            legend_ctx
                .candidates
                .iter()
                .any(|candidate| candidate.id == keep_id),
            "the selected legend should be a legal candidate"
        );
        assert!(
            replay_can_apply_legend_rule_choice_live(
                &ReplayRoot::Advance,
                &DecisionContext::SelectObjects(legend_ctx.clone()),
            ),
            "advance-sourced legend-rule object prompts can be applied to the live paused state"
        );
        assert!(
            !replay_can_apply_legend_rule_choice_live(
                &ReplayRoot::Response(PriorityResponse::PriorityAction(LegalAction::PassPriority,)),
                &DecisionContext::SelectObjects(legend_ctx),
            ),
            "non-advance replay roots still use root reexecution"
        );
    }
}

#[wasm_bindgen]
impl WasmGame {
    #[wasm_bindgen(js_name = selectGrandMeleeStack)]
    pub fn select_grand_melee_stack(
        &mut self,
        player_index: u8,
        marker: u32,
    ) -> Result<JsValue, JsValue> {
        self.select_grand_melee_stack_lane(player_index, marker)?;
        self.snapshot()
    }

    fn snapshot_state_shape_hash(&self) -> u64 {
        hash_debug_value(&(
            &self.priority_grants,
            &self.pass_intents,
            &self.loop_shortcut,
            self.game.players.len(),
            self.game
                .players
                .iter()
                .map(|p| (&p.name, p.life))
                .collect::<Vec<_>>(),
            self.game.turn.turn_number,
            self.game.turn.active_player,
            self.game.turn.phase,
            self.game.turn.step,
            combat_damage_step_for_runner(self.runner.as_ref()),
            self.game.object_ids_in_deterministic_order().len(),
            self.game.stack.len(),
        ))
    }

    fn snapshot_cache_key(
        &self,
        pending_cast_stack_id: Option<ObjectId>,
        cancelable: bool,
        undo_land_stable_id: Option<u64>,
        mana_payment_view: &Option<ManaPaymentView>,
    ) -> SnapshotCacheKey {
        SnapshotCacheKey {
            mutation_revision: self.game.mutation_revision(),
            state_shape_hash: self.snapshot_state_shape_hash(),
            zone_revision: self.game.zone_revisions().all,
            perspective: self.perspective,
            pending_decision_hash: hash_debug_value(&self.pending_decision),
            mana_payment_hash: hash_debug_value(mana_payment_view),
            game_over_hash: hash_debug_value(&self.game_over),
            pending_cast_stack_id,
            active_resolving_stack_hash: hash_debug_value(&self.active_resolving_stack_object),
            active_viewed_cards_hash: hash_debug_value(&(
                &self.active_viewed_cards,
                self.active_viewed_cards.as_ref().filter(|view| view.public)
                    .and(self.pending_decision.as_ref())
                    .filter(|decision| matches!(decision, DecisionContext::SelectObjects(_)))
                    .map(|_| self.active_audit_viewed_cards.as_slice()),
            )),
            crypto_requirements_hash: hash_debug_value(&self.last_crypto_requirements),
            static_library_top_visibility_hash: self.static_library_top_visibility_hash(),
            cancelable,
            undo_land_stable_id,
        }
    }

    #[cfg(test)]
    fn preview_typed_crypto_requirements(&mut self, command: UiCommand) -> Result<Vec<CryptoRequirementView>, JsValue> {
        self.preview_with_priority_policy(command, None)
    }

    fn preview_with_priority_policy(&mut self, command: UiCommand, update: Option<SharedPriorityPolicy>) -> Result<Vec<CryptoRequirementView>, JsValue> {
        // Exchange an exact local branch so speculative dispatch cannot disturb
        // live continuations, audit state, IDs, analysis jobs or rendering caches.
        let mut live = RuntimeSavepoint::capture(self);
        live.exchange(self);
        let previous_policy = std::mem::replace(&mut self.previewing_crypto_requirements, true);
        let result = self.dispatch_with_priority_policy(command, update, 0.0)
            .map(|_| self.last_crypto_requirements.clone());
        self.previewing_crypto_requirements = previous_policy;
        live.exchange(self);
        result
    }

    fn finish_dispatch_with_snapshot(
        &mut self,
        started_at: PerfTimer,
        mut perf: DispatchPerfMetrics,
    ) -> Result<JsValue, JsValue> {
        let snapshot = self.snapshot();
        perf.snapshot = self.last_snapshot_perf.clone();
        perf.total_dispatch_ms = started_at.elapsed_ms();
        self.store_dispatch_perf_at(perf);
        snapshot
    }

    fn store_dispatch_perf(&mut self, started_at: PerfTimer, mut perf: DispatchPerfMetrics) {
        perf.total_dispatch_ms = started_at.elapsed_ms();
        self.store_dispatch_perf_at(perf);
    }

    fn store_dispatch_perf_at(&mut self, perf: DispatchPerfMetrics) {
        self.last_dispatch_perf = Some(perf);
    }

    /// Fill in what the route did not record, and correct what it recorded too
    /// early.
    ///
    /// Routes publish their metrics at different points: `live_priority_response`
    /// publishes before the advance and snapshot that follow it, and the runner
    /// and pregame routes do not publish at all. The worker, meanwhile, measures
    /// the whole wasm call. Unless `total_dispatch_ms` means the same span, a
    /// slow dispatch reads as unexplained time and a route with no metrics is
    /// indistinguishable from one that was never taken.
    fn finalize_dispatch_perf(&mut self, started_at: PerfTimer, succeeded: bool) {
        let advances = std::mem::take(&mut self.dispatch_advance_until_decision_perfs);
        let mut perf = self
            .last_dispatch_perf
            .take()
            .unwrap_or_else(|| DispatchPerfMetrics {
                route_kind: "unrecorded".to_string(),
                outcome_kind: if succeeded { "ok" } else { "error" }.to_string(),
                ..DispatchPerfMetrics::default()
            });
        perf.advance_until_decision_calls.extend(advances);
        if perf.advance_until_decision.is_none() {
            perf.advance_until_decision = perf.advance_until_decision_calls.last().cloned();
        }
        if perf.snapshot.is_none() {
            perf.snapshot = self.last_snapshot_perf.clone();
        }
        perf.total_dispatch_ms = started_at.elapsed_ms();
        self.last_dispatch_perf = Some(perf);
    }

    fn current_mana_payment_view_checked(&self) -> Result<Option<ManaPaymentView>, ironsmith::effects::ExecutionError> {
        let Some(DecisionContext::ManaPayment(context)) = self.pending_decision.as_ref() else {
            self.mana_activation_inventory_cache.borrow_mut().take();
            return Ok(None);
        };
        // A valid proposal must not wait for speculative alternatives. Those are
        // computed on an isolated runtime after this snapshot reaches the UI.
        let mut cache = self.mana_activation_inventory_cache.borrow_mut();
        if !self.defer_mana_options {
            let mut inventory_request = context.request.clone();
            inventory_request.preferences = Default::default();
            let inventory_key = hash_debug_value(&(
                &inventory_request, self.game.mutation_revision(), self.game.derived_view_revision(),
                self.game.zone_revisions().all, &self.game.players, &self.game.turn,
            ));
            if cache.as_ref().is_none_or(|(key, _)| *key != inventory_key) {
                *cache = Some((inventory_key, mana_activation_option_views(&self.game, &inventory_request)?));
            }
        }
        let manual = if self.defer_mana_options {
            immediate_manual_mana_ability_views(&self.game, &context.request)?
        } else {
            manual_mana_ability_views(&self.game, &context.request)?
        };
        let options = if self.defer_mana_options { &[][..] } else { &cache.as_ref().unwrap().1[..] };
        // A cost/effect decision inside a manual mana activation temporarily owns
        // the payment UI. Only reuse the parent's provisional view when it matches.
        let parent = self
            .priority_state
            .pending_cast
            .as_ref()
            .and_then(|pending| mana_payment_view_from_pending_cast(&self.game, pending, options, &manual))
            .or_else(|| {
                self.priority_state
                    .pending_activation
                    .as_ref()
                    .and_then(|pending| {
                        mana_payment_view_from_pending_activation(&self.game, pending, options, &manual)
                    })
            });
        if let Some(mut view) = parent
            && view.request_hash == context.plan.request_hash.to_string()
            && view.plan_id == context.plan.id.to_string()
        {
            view.editor.activation_options_complete = !self.defer_mana_options;
            return Ok(Some(view));
        }
        let mut view = mana_payment_view_from_context(&self.game, context, options, &manual);
        view.editor.activation_options_complete = !self.defer_mana_options;
        Ok(Some(view))
    }

    #[cfg(test)]
    fn current_mana_payment_view(&self) -> Option<ManaPaymentView> {
        self.current_mana_payment_view_checked().expect("fixture payment analysis must complete")
    }

    fn pending_priority_decision_is_stale(&self) -> bool {
        if self.pregame.is_some() {
            return false;
        }
        if let Some(DecisionContext::Priority(priority)) = self.pending_decision.as_ref()
            && self.game.turn.priority_player != Some(priority.player)
        {
            return true;
        }
        false
    }

    fn recompute_stale_priority_decision(&mut self) -> Result<(), JsValue> {
        if self.pending_priority_decision_is_stale() {
            self.rebuild_stale_priority_decision().map_err(|error| JsValue::from_str(&format!("priority action analysis failed: {error}")))?;
        }
        Ok(())
    }

    fn rebuild_stale_priority_decision(&mut self) -> Result<bool, ironsmith::game_loop::GameLoopError> {
        if !self.pending_priority_decision_is_stale() {
            return Ok(false);
        }
        let Some(priority_player) = self.game.turn.priority_player else {
            self.pending_decision = None;
            return Ok(true);
        };
        self.pending_decision = Some(DecisionContext::Priority(
            ironsmith::game_loop::priority_context(&self.game, priority_player)?,
        ));
        self.runner_pending_decision = false;
        Ok(true)
    }

    fn should_preserve_decision_after_hidden_reveal(&self) -> bool {
        if self.pending_priority_decision_is_stale() {
            return false;
        }
        self.pending_live_continuation.is_some()
            || self.pending_replay_action.is_some()
            || self.runner_pending_decision
            || self.active_viewed_cards.is_some()
            || self.pending_decision.is_some()
    }

    fn reveal_hidden_card_in_live_continuation_checkpoint(
        &mut self,
        owner: PlayerId,
        slots: &[u16],
        commitments: &[String],
        definition: &CardDefinition,
    ) {
        let Some(continuation) = self.pending_live_continuation.as_mut() else {
            return;
        };
        // Card definitions may be loaded lazily while a live replay is suspended.
        // Keep their allocator progress outside the rollback boundary so the next
        // lazy definition cannot reuse a CardId already cached by the game.
        continuation.checkpoint.id_counters.card = snapshot_id_counters().card;
        continuation.speculative_progress = None;
        let target =
            continuation
                .checkpoint
                .game
                .hidden_card_entries()
                .find_map(|(object_id, info)| {
                    if info.owner != owner {
                        return None;
                    }
                    let slot_matches = slots.iter().any(|slot| {
                        info.slot == *slot
                            || info
                                .public_slot
                                .is_some_and(|public_slot| public_slot == *slot)
                    });
                    if !slot_matches {
                        return None;
                    }
                    let commitment_matches =
                        commitments.iter().all(|commitment| commitment.is_empty())
                            || commitments
                                .iter()
                                .filter(|commitment| !commitment.is_empty())
                                .any(|commitment| {
                                    info.commitment == *commitment
                                        || info.public_commitment.as_deref()
                                            == Some(commitment.as_str())
                                });
                    commitment_matches.then_some(*object_id)
                });
        if let Some(object_id) = target {
            continuation
                .checkpoint
                .game
                .register_linked_face_family_from_catalog(definition, &self.registry);
            let _ = continuation
                .checkpoint
                .game
                .reveal_hidden_card_with_definition(object_id, definition);
        }
    }

    /// A committed deck entry may carry the colors circled for the card as
    /// its owner built the deck ("Cryptic Spires ({W}{B})"). The choice is
    /// keyed by the card's stable identity, so record it in the live game and
    /// in every pending checkpoint copy: a rollback must not lose it. A note
    /// that does not fit the card is ignored (match validation rejects it).
    fn record_revealed_decklist_color_note(&mut self, object_id: ObjectId, decklist_name: &str) {
        let (_, Some(note)) = ironsmith::game_state::split_deck_construction_color_note(decklist_name)
        else {
            return;
        };
        if self
            .game
            .apply_deck_construction_color_note(object_id, decklist_name)
            .is_err()
        {
            return;
        }
        let Some(stable_id) = self.game.object(object_id).map(|object| object.stable_id) else {
            return;
        };
        if let Some(replay) = self.pending_replay_action.as_mut() {
            replay.checkpoint.game.set_deck_construction_chosen_colors(stable_id, note.colors);
        }
        if let Some(continuation) = self.pending_live_continuation.as_mut() {
            continuation
                .checkpoint
                .game
                .set_deck_construction_chosen_colors(stable_id, note.colors);
        }
        if let Some(checkpoint) = self.pending_action_checkpoint.as_mut() {
            checkpoint.game.set_deck_construction_chosen_colors(stable_id, note.colors);
        }
        if let Some(checkpoint) = self.priority_epoch_checkpoint.as_mut() {
            checkpoint.game.set_deck_construction_chosen_colors(stable_id, note.colors);
        }
    }

    fn reveal_hidden_position_in_live_continuation_checkpoint(
        &mut self,
        owner: PlayerId,
        position: u16,
        position_commitment: Option<&str>,
        updated_info: ironsmith::game_state::HiddenCardInfo,
        definition: &CardDefinition,
    ) {
        let Some(continuation) = self.pending_live_continuation.as_mut() else {
            return;
        };
        continuation.checkpoint.id_counters.card = snapshot_id_counters().card;
        continuation.speculative_progress = None;
        let target = hidden_position_continuation_target(
            continuation.checkpoint.game.hidden_card_entries(),
            owner,
            position,
            position_commitment,
        );
        if let Some((object_id, zone)) = target {
            let mut continuation_info = updated_info;
            continuation_info.zone = zone;
            continuation
                .checkpoint
                .game
                .set_hidden_card_info(object_id, continuation_info);
            continuation
                .checkpoint
                .game
                .register_linked_face_family_from_catalog(definition, &self.registry);
            let _ = continuation
                .checkpoint
                .game
                .reveal_hidden_card_with_definition(object_id, definition);
        }
    }

    fn finish_hidden_card_reveal(&mut self, recompute_decision: bool) -> Result<JsValue, JsValue> {
        self.last_crypto_requirements.clear();
        self.pending_crypto_audit_before = None;
        // A staged cast/activation owns the pending decision: recomputing here
        // would discard the chain prompt and advance to a fresh priority
        // decision while priority_state still holds the staged action, so the
        // chain's remaining decision commands (synced from the actor) would no
        // longer match the pending decision and the peer would flag a cheat.
        let mid_action_chain = self.priority_state.has_opened_exile_play_receipt()
            || self.priority_state.pending_activation.is_some()
            || self.priority_state.pending_cast.is_some()
            || self.pending_live_continuation.is_some();
        let recompute_decision = recompute_decision && !mid_action_chain;
        if !recompute_decision && self.rebuild_stale_priority_decision().map_err(|error| JsValue::from_str(&format!("priority action analysis failed: {error}")))? {
            return self.snapshot();
        }
        let preserve_decision =
            !recompute_decision && self.should_preserve_decision_after_hidden_reveal();
        if preserve_decision {
            if self.pending_live_continuation.is_some() {
                return self.refresh_live_continuation();
            }
            return self.snapshot();
        }
        self.recompute_ui_decision()?;
        self.snapshot()
    }

    fn pending_trigger_stack_objects(&self) -> Vec<StackObjectSnapshot> {
        if self.priority_state.pending_cast.is_some()
            || self.priority_state.pending_activation.is_some()
        {
            return Vec::new();
        }

        let Some(ironsmith::decisions::context::DecisionContext::Targets(ctx)) =
            self.pending_decision.as_ref()
        else {
            return Vec::new();
        };

        let has_matching_target_prompt = self.trigger_queue.entries.iter().any(|trigger| {
            trigger.source == ctx.source
                && trigger.controller == ctx.player
                && !trigger.ability.choices.is_empty()
                && trigger.ability.choices.len() == ctx.requirements.len()
        });
        if !has_matching_target_prompt {
            return Vec::new();
        }

        self.trigger_queue
            .entries
            .iter()
            .enumerate()
            .map(|(index, trigger)| {
                let mut entry = StackEntry::ability(
                    trigger.source,
                    trigger.controller,
                    trigger.ability.effects.clone(),
                )
                .with_source_info(trigger.source_stable_id, trigger.source_name.clone())
                .with_trigger_identity(trigger.trigger_identity)
                .with_triggering_event(trigger.triggering_event.clone())
                .with_tagged_objects(trigger.tagged_objects.clone())
                .with_provenance(trigger.triggering_event.provenance());
                if let Some(snapshot) = trigger.source_snapshot.clone() {
                    entry = entry.with_source_snapshot(snapshot);
                }
                if let Some(x_value) = trigger.x_value {
                    entry.x_value = Some(x_value);
                }
                if let Some(intervening_if) = trigger.ability.intervening_if.clone() {
                    entry = entry.with_intervening_if(intervening_if);
                }

                let mut snapshot = build_stack_object_snapshot(
                    &self.game,
                    self.perspective,
                    self.active_viewed_cards.as_ref(),
                    &entry,
                );
                snapshot.id = pending_stack_preview_id(index);
                snapshot
            })
            .collect()
    }

    // Keep runtime construction independent of catalog loading so native
    // scenarios can supply just the definitions they exercise.
    fn new_with_registry(registry: CardRegistry) -> Self {
        let priority_state = PriorityLoopState::new(2);
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        game.set_conjure_loader(Self::embedded_card_faces);
        Self {
            priority_grants: Default::default(),
            pass_intents: Default::default(),
            sticker_sheet_catalog: HashMap::new(),
            pending_sticker_sheet_pools: None,
            revealed_sticker_sheets: Vec::new(),
            loop_shortcut: None,
            previewing_crypto_requirements: false,
            deferring_priority_snapshot: false,
            runtime_identity_origin_available: true,
            game,
            registry,
            trigger_queue: TriggerQueue::new(),
            priority_state,
            pregame: None,
            match_format: MatchFormatInput::Normal,
            runtime_savepoints: HashMap::new(),
            next_runtime_savepoint: 0,
            priority_analysis_job: None,
            priority_affordability_cache: HashMap::new(),
            priority_affordability_seed_key: None,
            priority_affordability_completed_key: None,
            payment_analysis_job: None,
            inspector_analysis_job: None,
            last_analysis_slice_nodes: 0,
            pending_decision: None,
            pending_replay_action: None,
            pending_action_checkpoint: None,
            pending_live_action_root: None,
            action_draft: ActionDraftMode::Off,
            prompt_follows_action: false,
            payment_disclosure: None,
            payment_disclosure_generation: 0,
            pending_live_continuation: None,
            game_over: None,
            perspective: PlayerId::from_index(0),
            runner: None,
            grand_melee_host_lanes: HashMap::new(),
            suspended_subgame_hosts: Vec::new(),
            pending_puzzle_start: false,
            runner_awaiting_priority: false,
            runner_pending_decision: false,
            auto_cleanup_discard: true,
            priority_epoch_checkpoint: None,
            priority_epoch_has_undoable_action: false,
            priority_epoch_undo_locked_by_mana: false,
            irreversible_mana_lock_generation: 0,
            priority_epoch_undo_locked_by_disclosure: false,
            priority_epoch_undo_land_stable_id: None,
            semantic_threshold: 0.0,
            snapshot_serial: 0,
            active_viewed_cards: None,
            active_audit_viewed_cards: Vec::new(),
            pending_decision_game: None,
            last_crypto_requirements: Vec::new(),
            pending_crypto_audit_before: None,
            active_resolving_stack_object: None,
            duel_ai: None,
            loaded_decks: Vec::new(),
            external_parse_sources: HashMap::new(),
            original_printed_card_sources: HashMap::new(),
            pending_setup_shuffles: Vec::new(),
            external_compile_errors: HashMap::new(),
            external_semantic_scores: HashMap::new(),
            last_snapshot_perf: None,
            last_replay_execution_perf: None,
            last_advance_until_decision_perf: None,
            dispatch_advance_until_decision_perfs: Vec::new(),
            last_dispatch_perf: None,
            snapshot_object_view_cache: Box::default(),
            hidden_card_memory: HiddenCardMemory::default(),
            #[cfg(target_arch = "wasm32")]
            snapshot_js_encoding_cache: SnapshotJsEncodingCache::default(),
            manabrew_game_id: "ironsmith-uninitialized".to_string(),
            manabrew_human_players: vec![true, true],
            manabrew_next_prompt_id: 1,
            manabrew_open_prompt: None,
            manabrew_verified: false,
            manabrew_forced_command: None,
            manabrew_holds: Default::default(),
            cached_snapshot: None,
            defer_mana_options: false,
            automation_snapshot: false,
            mana_activation_inventory_cache: Default::default(),
        }
    }

    /// Construct a demo game with two players.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        // Source-enabled hosts retain the builtin dungeon catalog, baked at
        // build time so fresh worker creation does not invoke the compiler.
        #[cfg(feature = "dynamic-compile")]
        if let Err(error) = Self::register_baked_builtin_dungeons() {
            eprintln!("[ironsmith] builtin dungeon artifacts failed to load: {error}");
        }
        #[cfg(test)]
        let registry = {
            static FIXTURE_REGISTRY: std::sync::OnceLock<CardRegistry> =
                std::sync::OnceLock::new();
            FIXTURE_REGISTRY
                .get_or_init(|| {
                    let mut registry = CardRegistry::new();
                    ironsmith_registry_test::cards::register_builtin_handwritten_cards_if(
                        &mut registry,
                        |constructor| {
                            matches!(
                                constructor,
                                "basic_forest"
                                    | "basic_island"
                                    | "basic_mountain"
                                    | "basic_plains"
                                    | "basic_swamp"
                                    | "black_lotus"
                                    | "blood_artist"
                                    | "breaking"
                                    | "command_tower"
                                    | "culling_the_weak"
                                    | "emrakul_the_promised_end"
                                    | "entering"
                                    | "gemstone_caverns"
                                    | "grizzly_bears"
                                    | "lightning_bolt"
                                    | "ornithopter"
                                    | "phyrexian_tower"
                                    | "polluted_delta"
                                    | "serum_powder"
                                    | "sol_ring"
                                    | "stoke_the_flames"
                                    | "tainted_pact"
                                    | "urzas_saga"
                                    | "yawgmoth_thran_physician"
                            )
                        },
                    );
                    registry
                })
                .clone()
        };
        #[cfg(not(test))]
        let registry = CardRegistry::new();
        Self::new_with_registry(registry)
    }

    #[wasm_bindgen(js_name = setAutoChooseSingleObjectDecisions)]
    pub fn set_auto_choose_single_object_decisions(&mut self, enabled: bool) {
        self.game.set_auto_choose_single_object_decisions(enabled);
    }

    /// Enable the CR 801 multiplayer option in current player-seat order.
    #[wasm_bindgen(js_name = setLimitedRangeOfInfluence)]
    pub fn set_limited_range_of_influence(&mut self, ranges: JsValue) -> Result<(), JsValue> {
        let ranges: Vec<u8> = serde_wasm_bindgen::from_value(ranges)
            .map_err(|error| JsValue::from_str(&format!("invalid ranges: {error}")))?;
        let seats = self.game.players.iter().map(|player| player.id).collect();
        self.game
            .enable_limited_range_of_influence(seats, ranges)
            .map_err(|error| JsValue::from_str(&error))
    }

    /// Enable or disable the CR 803 attack-left/attack-right option.
    #[wasm_bindgen(js_name = setAttackDirection)]
    pub fn set_attack_direction(&mut self, direction: Option<String>) -> Result<(), JsValue> {
        let direction = match direction.as_deref() {
            None | Some("") => None,
            Some("left") => Some(ironsmith::game_state::AttackDirection::Left),
            Some("right") => Some(ironsmith::game_state::AttackDirection::Right),
            Some(other) => {
                return Err(JsValue::from_str(&format!(
                    "invalid attack direction '{other}'; expected 'left', 'right', or null"
                )));
            }
        };
        self.game.set_attack_direction(direction);
        Ok(())
    }

    /// Configure explicit multiplayer teams as arrays of player indices.
    #[wasm_bindgen(js_name = setTeams)]
    pub fn set_teams(&mut self, teams: JsValue) -> Result<(), JsValue> {
        let teams: Vec<Vec<u8>> = serde_wasm_bindgen::from_value(teams)
            .map_err(|error| JsValue::from_str(&format!("invalid teams: {error}")))?;
        self.game
            .set_teams(
                teams
                    .into_iter()
                    .map(|team| team.into_iter().map(PlayerId::from_index).collect())
                    .collect(),
            )
            .map_err(|error| JsValue::from_str(&error))
    }

    /// Enable or disable the CR 804 deploy-creatures option.
    #[wasm_bindgen(js_name = setDeployCreatures)]
    pub fn set_deploy_creatures(&mut self, enabled: bool) {
        self.game.set_deploy_creatures(enabled);
    }

    /// Enable or disable the CR 805 shared-team-turns option.
    #[wasm_bindgen(js_name = setSharedTeamTurns)]
    pub fn set_shared_team_turns(&mut self, enabled: bool) -> Result<(), JsValue> {
        if enabled {
            self.game
                .enable_shared_team_turns()
                .map_err(|error| JsValue::from_str(&error))
        } else {
            self.game.disable_shared_team_turns();
            Ok(())
        }
    }

    /// Record one team's chosen within-team order for CR 805 simultaneous
    /// choices, actions, and trigger placement.
    #[wasm_bindgen(js_name = setSharedTeamMemberOrder)]
    pub fn set_shared_team_member_order(
        &mut self,
        team: usize,
        order: JsValue,
    ) -> Result<(), JsValue> {
        let order: Vec<u8> = serde_wasm_bindgen::from_value(order)
            .map_err(|error| JsValue::from_str(&format!("invalid team member order: {error}")))?;
        self.game
            .set_shared_team_member_order(
                team,
                order.into_iter().map(PlayerId::from_index).collect(),
            )
            .map_err(|error| JsValue::from_str(&error))?;
        if let Some(pregame) = self.pregame.as_mut() {
            let order = self.game.team_apnap_player_order();
            let reorder = |players: &mut [PlayerId]| {
                players.sort_by_key(|player| order.iter().position(|seat| seat == player));
            };
            let pinned = usize::from(pregame.current_player_started_action);
            match &mut pregame.stage {
                PregameStage::OpeningActions { current_index, .. } => {
                    reorder(&mut pregame.player_order[*current_index + pinned..]);
                }
                PregameStage::MulliganDecision { undecided_players, .. } => {
                    reorder(&mut undecided_players[pinned..]);
                    pregame.player_order = order;
                }
                PregameStage::MulliganRedraws { queue, mulliganers } => {
                    reorder(queue);
                    reorder(mulliganers);
                    pregame.player_order = order;
                }
                PregameStage::BottomCards { queue, pending_order, resume_mulligan_decision, .. } => {
                    let pinned = usize::from(pregame.current_player_started_action || pending_order.is_some());
                    reorder(&mut queue[pinned..]);
                    reorder(resume_mulligan_decision);
                    pregame.player_order = order;
                }
                _ => pregame.player_order = order,
            }
            self.pending_decision = self.build_pregame_decision()?;
        }
        Ok(())
    }

    /// Reset game with custom player names and starting life.
    #[wasm_bindgen(js_name = reset)]
    pub fn reset_from_js(
        &mut self,
        player_names: JsValue,
        starting_life: i32,
        seed: Option<u32>,
    ) -> Result<(), JsValue> {
        let names: Vec<String> = serde_wasm_bindgen::from_value(player_names)
            .map_err(|e| JsValue::from_str(&format!("invalid player_names: {e}")))?;

        if names.is_empty() {
            return Err(JsValue::from_str("player_names cannot be empty"));
        }

        // Browser resets supply a fresh seed in the recorded worker command.
        // Preserve older replay journals that predate the explicit seed argument.
        let seed = seed.map(u64::from).unwrap_or_else(|| {
            deterministic_match_seed(
                &names,
                starting_life,
                MatchFormatInput::Normal,
                None,
                None,
                7,
            )
        });
        self.initialize_empty_match(names, starting_life, seed);
        self.populate_demo_libraries()
            .map_err(|error| JsValue::from_str(&error))?;
        self.finish_match_setup(7)
            .map_err(|error| JsValue::from_str(&error))
    }

    /// Prepare an empty match for puzzle/board-position zone imports.
    #[wasm_bindgen(js_name = resetEmpty)]
    pub fn reset_empty_from_js(
        &mut self,
        player_names: JsValue,
        starting_life: i32,
        seed: Option<u32>,
    ) -> Result<(), JsValue> {
        let names: Vec<String> = serde_wasm_bindgen::from_value(player_names)
            .map_err(|e| JsValue::from_str(&format!("invalid player_names: {e}")))?;

        if names.is_empty() {
            return Err(JsValue::from_str("player_names cannot be empty"));
        }

        // Browser resets supply a fresh seed in the recorded worker command.
        // Preserve older replay journals that predate the explicit seed argument.
        let seed = seed.map(u64::from).unwrap_or_else(|| {
            deterministic_match_seed(
                &names,
                starting_life,
                MatchFormatInput::Normal,
                None,
                None,
                0,
            )
        });
        self.initialize_empty_match(names, starting_life, seed);
        self.reset_runtime_state();
        Ok(())
    }

    fn refresh_after_puzzle_edit(&mut self) -> Result<(), JsValue> {
        if self.runner.is_none() && self.pending_decision.is_none() && self.pregame.is_none()
            && self.game_over.is_none() && self.loaded_decks.is_empty()
        {
            self.pending_puzzle_start = true;
            Ok(())
        } else {
            self.recompute_ui_decision()
        }
    }

    /// Finish a puzzle import after all requested zones have been populated.
    #[wasm_bindgen(js_name = finishPuzzleSetup)]
    pub fn finish_puzzle_setup(&mut self) -> Result<(), JsValue> {
        // Imported positions already supply their hands and battlefield.
        // Start the turn runner directly, without opening-hand decisions or draws.
        if self.runner.is_some() {
            // A live edit or an earlier finish already started this turn.
            self.pending_puzzle_start = false;
            return Ok(());
        }
        if self.match_format == MatchFormatInput::Planechase
            && self.game.face_up_planar_objects().is_empty()
        {
            self.game.reveal_starting_plane().map_err(|error| JsValue::from_str(&error))?;
        }
        self.reset_runtime_state();
        self.recompute_ui_decision()
    }

    /// Seats whose hidden draws open an owner reveal window (Miracle).
    ///
    /// In a hidden-deck match every peer must agree on this, so it is derived
    /// only from public inputs: the open decklists when the match publishes
    /// them (a seat qualifies when a listed card can trigger as it is drawn or
    /// grants miracle), otherwise every seat with a hidden deck qualifies.
    /// Unknown card names count as qualifying.
    ///
    /// Every listed name is loaded first: the registry is filled lazily, so
    /// without this an engine that already held some of these cards (its own
    /// deck from deck validation, an earlier match) would judge them while a
    /// peer that never loaded them counts them as unknown, and only that peer
    /// would open a draw reveal window.
    fn hidden_draw_reveal_players_for_setup(
        &mut self,
        hidden_manifests: &[HiddenDeckManifestInput],
        public_decklists: Option<&[Vec<String>]>,
        commanders: Option<&[Vec<String>]>,
    ) -> Vec<PlayerId> {
        if let Some(lists) = public_decklists {
            let names = lists
                .iter()
                .chain(commanders.into_iter().flatten())
                .flatten()
                .map(String::as_str)
                .collect::<Vec<_>>();
            self.ensure_card_definitions_loaded(names);
        }
        let mut seats = hidden_manifests
            .iter()
            .map(|manifest| manifest.owner)
            .collect::<Vec<_>>();
        seats.sort_unstable();
        seats.dedup();
        seats
            .into_iter()
            .filter(|&seat| {
                let Some(lists) = public_decklists else {
                    return true;
                };
                let Some(list) = lists.get(usize::from(seat)) else {
                    return true;
                };
                let seat_commanders = commanders
                    .and_then(|commanders| commanders.get(usize::from(seat)))
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                list.iter().chain(seat_commanders).any(|name| {
                    self.find_card_definition(name)
                        .is_none_or(card_definition_may_trigger_when_drawn)
                })
            })
            .map(PlayerId::from_index)
            .collect()
    }

    /// Seats whose open decklist may hold a card with splice (see
    /// `GameState::set_hidden_splice_players`). Judged like
    /// `hidden_draw_reveal_players_for_setup`, after it loaded every listed
    /// name; an unknown card counts as possibly having splice.
    fn hidden_splice_players_for_setup(
        &self,
        hidden_manifests: &[HiddenDeckManifestInput],
        public_decklists: Option<&[Vec<String>]>,
        commanders: Option<&[Vec<String>]>,
    ) -> Vec<PlayerId> {
        let mut seats = hidden_manifests
            .iter()
            .map(|manifest| manifest.owner)
            .collect::<Vec<_>>();
        seats.sort_unstable();
        seats.dedup();
        seats
            .into_iter()
            .filter(|&seat| {
                let Some(lists) = public_decklists else {
                    return true;
                };
                let Some(list) = lists.get(usize::from(seat)) else {
                    return true;
                };
                let seat_commanders = commanders
                    .and_then(|commanders| commanders.get(usize::from(seat)))
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                list.iter().chain(seat_commanders).any(|name| {
                    self.find_card_definition(name)
                        .is_none_or(card_definition_has_splice)
                })
            })
            .map(PlayerId::from_index)
            .collect()
    }

    /// Seats whose open decklist may hold a card with an event-linked
    /// hand-reveal casting permission (see
    /// `GameState::set_hidden_hand_event_reveal_players`). Judged like
    /// `hidden_draw_reveal_players_for_setup`, after it loaded every listed
    /// name; an unknown card counts as possibly having one. Seats without a
    /// hidden deck never hold a private hand card, so they are left out.
    fn hidden_hand_event_reveal_players_for_setup(
        &self,
        hidden_manifests: &[HiddenDeckManifestInput],
        public_decklists: Option<&[Vec<String>]>,
        commanders: Option<&[Vec<String>]>,
    ) -> Option<Vec<PlayerId>> {
        let lists = public_decklists?;
        let mut seats = hidden_manifests
            .iter()
            .map(|manifest| manifest.owner)
            .collect::<Vec<_>>();
        seats.sort_unstable();
        seats.dedup();
        Some(seats
            .into_iter()
            .filter(|&seat| {
                let Some(list) = lists.get(usize::from(seat)) else {
                    return true;
                };
                let seat_commanders = commanders
                    .and_then(|commanders| commanders.get(usize::from(seat)))
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                list.iter().chain(seat_commanders).any(|name| {
                    self.find_card_definition(name)
                        .is_none_or(card_definition_has_hand_event_reveal_cast)
                })
            })
            .map(PlayerId::from_index)
            .collect())
    }

    /// Start a fully specified match from a synchronized lobby payload.
    #[wasm_bindgen(js_name = startMatch)]
    pub fn start_match(&mut self, config: JsValue) -> Result<JsValue, JsValue> {
        let companion_selections: CompanionSelectionsInput =
            serde_wasm_bindgen::from_value(config.clone())
                .map_err(|e| JsValue::from_str(&format!("invalid companion match config: {e}")))?;
        let sticker_selections: StickerSheetSelectionsInput =
            serde_wasm_bindgen::from_value(config.clone())
                .map_err(|e| JsValue::from_str(&format!("invalid sticker sheet match config: {e}")))?;
        let config: MatchSetupInput = serde_wasm_bindgen::from_value(config)
            .map_err(|e| JsValue::from_str(&format!("invalid match config: {e}")))?;
        self.apply_match_setup_with_stickers(
            config,
            companion_selections.companions,
            sticker_selections.sticker_sheets,
        )
        .map_err(|error| JsValue::from_str(&error))?;
        self.snapshot()
    }

    #[cfg(test)]
    fn apply_match_setup(&mut self, config: MatchSetupInput) -> Result<(), JsValue> {
        self.apply_match_setup_with_companions(config, None)
    }

    /// Match setup with each player's sticker sheets (CR 103.2d). The sheets
    /// are validated before anything changes, then handed to pregame.
    fn apply_match_setup_with_stickers(
        &mut self,
        config: MatchSetupInput,
        companions: Option<Vec<Option<String>>>,
        sticker_sheets: Option<Vec<Vec<String>>>,
    ) -> Result<(), String> {
        let pools = sticker_sheets.unwrap_or_default();
        self.validate_sticker_sheet_pools(&pools, config.player_names.len(), config.format)?;
        self.revealed_sticker_sheets.clear();
        self.pending_sticker_sheet_pools = (!pools.iter().all(Vec::is_empty)).then_some(pools);
        let result = self.apply_match_setup_with_companions_native(config, companions);
        self.pending_sticker_sheet_pools = None;
        result
    }

    #[cfg(test)]
    fn apply_match_setup_with_companions(
        &mut self,
        config: MatchSetupInput,
        companions: Option<Vec<Option<String>>>,
    ) -> Result<(), JsValue> {
        self.apply_match_setup_with_companions_native(config, companions)
            .map_err(|error| JsValue::from_str(&error))
    }

    fn apply_match_setup_with_companions_native(
        &mut self,
        config: MatchSetupInput,
        companions: Option<Vec<Option<String>>>,
    ) -> Result<(), String> {
        if config.player_names.is_empty() {
            return Err("player_names cannot be empty".to_string());
        }

        let player_count = config.player_names.len();
        let opening_hand_size = config
            .format
            .effective_opening_hand_size(config.opening_hand_size);
        let starting_life = config
            .format
            .effective_starting_life(player_count, config.starting_life);
        let hidden_manifests = config.hidden_deck_manifests.as_deref().unwrap_or(&[]);
        config.validate_multiplayer_profile()?;
        let prepared_companions = self.validate_companion_setup(&config, companions.as_deref())?;

        if matches!(
            config.format,
            MatchFormatInput::Normal
                | MatchFormatInput::FreeForAll
                | MatchFormatInput::GrandMelee
                | MatchFormatInput::TeamVsTeam
                | MatchFormatInput::Emperor
                | MatchFormatInput::TwoHeadedGiant
                | MatchFormatInput::AlternatingTeams
                | MatchFormatInput::Ante
                | MatchFormatInput::Planechase
                | MatchFormatInput::Vanguard
                | MatchFormatInput::Archenemy
                | MatchFormatInput::SupervillainRumble
        ) {
            if config
                .commanders
                .as_ref()
                .is_some_and(|commanders| commanders.iter().any(|list| !list.is_empty()))
            {
                return Err("normal constructed matches cannot designate commanders".to_string());
            }
            Self::validate_ante_manifest_visibility(config.format, hidden_manifests)?;
            self.validate_normal_constructed_setup(
                player_count,
                config.decks.as_deref(),
                config.sideboards.as_deref(),
                hidden_manifests,
            )?;
            self.validate_ante_card_legality_for_setup(
                config.decks.as_deref(),
                config.sideboards.as_deref(),
                config.format == MatchFormatInput::Ante,
            )?;
        }

        if config.format == MatchFormatInput::ConspiracyDraft {
            if config
                .commanders
                .as_ref()
                .is_some_and(|commanders| commanders.iter().any(|list| !list.is_empty()))
            {
                return Err("Conspiracy Draft games cannot designate commanders".to_string());
            }
            self.validate_conspiracy_limited_setup(
                player_count,
                config.decks.as_deref(),
                config.sideboards.as_deref(),
                hidden_manifests,
            )?;
            self.validate_ante_card_legality_for_setup(
                config.decks.as_deref(),
                config.sideboards.as_deref(),
                false,
            )?;
        }

        let prepared_planar_decks = match config.format {
            MatchFormatInput::Planechase => Some(
                self.load_planar_decks_for_setup(
                    config
                        .planar_decks
                        .as_deref()
                        .ok_or_else(|| "Planechase matches require planar decks".to_string())?,
                    player_count,
                )?,
            ),
            MatchFormatInput::GrandMelee
                if config
                    .planar_decks
                    .as_ref()
                    .is_some_and(|decks| !decks.is_empty()) =>
            {
                Some(self.load_planar_decks_for_setup(
                    config.planar_decks.as_deref().expect("checked nonempty"),
                    player_count,
                )?)
            }
            _ => {
                if config
                    .planar_decks
                    .as_ref()
                    .is_some_and(|decks| !decks.is_empty())
                {
                    return Err(
                        "planar decks may be supplied only for a Planechase match".to_string()
                    );
                }
                None
            }
        };

        let prepared_vanguards = match config.format {
            MatchFormatInput::Vanguard => Some(
                self.load_vanguards_for_setup(
                    config
                        .vanguards
                        .as_deref()
                        .ok_or_else(|| "Vanguard matches require vanguard cards".to_string())?,
                    player_count,
                )?,
            ),
            _ => {
                if config
                    .vanguards
                    .as_ref()
                    .is_some_and(|cards| !cards.is_empty())
                {
                    return Err(
                        "vanguard cards may be supplied only for a Vanguard match".to_string()
                    );
                }
                None
            }
        };

        let prepared_scheme_decks = match config.format {
            MatchFormatInput::Archenemy => Some(
                self.load_scheme_decks_for_setup(
                    config
                        .scheme_decks
                        .as_deref()
                        .ok_or_else(|| "Archenemy matches require scheme decks".to_string())?,
                    player_count,
                    ironsmith::game_state::ArchenemyVariant::Default,
                )?,
            ),
            MatchFormatInput::SupervillainRumble => Some(self.load_scheme_decks_for_setup(
                config.scheme_decks.as_deref().ok_or_else(|| {
                    "Supervillain Rumble matches require scheme decks".to_string()
                })?,
                player_count,
                ironsmith::game_state::ArchenemyVariant::SupervillainRumble,
            )?),
            MatchFormatInput::ArchenemyCommander => Some(self.load_scheme_decks_for_setup(
                config.scheme_decks.as_deref().ok_or_else(|| {
                    "Archenemy Commander matches require scheme decks".to_string()
                })?,
                player_count,
                ironsmith::game_state::ArchenemyVariant::Commander,
            )?),
            _ => {
                if config
                    .scheme_decks
                    .as_ref()
                    .is_some_and(|decks| decks.iter().any(|deck| !deck.is_empty()))
                {
                    return Err(
                        "scheme decks may be supplied only for an Archenemy match".to_string()
                    );
                }
                None
            }
        };

        let prepared_conspiracies = match config.format {
            MatchFormatInput::ConspiracyDraft => Some(self.load_conspiracies_for_setup(
                config.conspiracies.as_deref().ok_or_else(|| {
                    "Conspiracy Draft games require conspiracy selections".to_string()
                })?,
                config.sideboards.as_deref().ok_or_else(|| {
                    "Conspiracy Draft games require drafted sideboards".to_string()
                })?,
                player_count,
            )?),
            _ => {
                if config
                    .conspiracies
                    .as_ref()
                    .is_some_and(|lists| lists.iter().any(|list| !list.is_empty()))
                {
                    return Err(
                        "conspiracies may be supplied only for a Conspiracy Draft game".to_string(),
                    );
                }
                None
            }
        };

        if config.format.uses_commander_setup() {
            let Some(decks) = config.decks.as_ref() else {
                return Err("commander-variant matches require explicit decklists".to_string());
            };
            let Some(commanders) = config.commanders.as_ref() else {
                return Err("commander-variant matches require commander lists".to_string());
            };
            match config.format {
                MatchFormatInput::Commander
                | MatchFormatInput::PauperCommander
                | MatchFormatInput::ArchenemyCommander => self
                    .validate_commander_setup(
                        config.format,
                        player_count,
                        decks,
                        commanders,
                        config.sideboards.as_deref(),
                        hidden_manifests,
                    )?,
                MatchFormatInput::CommanderDraft => self.validate_commander_draft_setup(
                    player_count,
                    decks,
                    commanders,
                    config.sideboards.as_deref(),
                    hidden_manifests,
                    config
                        .commander_draft
                        .as_ref()
                        .expect("validated Commander Draft metadata"),
                )?,
                MatchFormatInput::Brawl if hidden_manifests.is_empty() => {
                    self.validate_brawl_setup(decks, commanders)?
                }
                MatchFormatInput::Brawl => {
                    for (player_index, commander_list) in commanders.iter().enumerate() {
                        if commander_list.len() != 1 {
                            return Err("Brawl matches require exactly one commander per player"
                                .to_string());
                        }
                        let Some(manifest) = hidden_manifests
                            .iter()
                            .find(|manifest| usize::from(manifest.owner) == player_index)
                        else {
                            return Err(
                                "Brawl committed setup requires one hidden manifest per player"
                                    .to_string(),
                            );
                        };
                        if manifest.deck_count != 59 || manifest.commander_count != 1 {
                            return Err("Brawl committed setup requires 59 main-deck cards and one commander per player".to_string());
                        }
                    }
                }
                MatchFormatInput::Normal
                | MatchFormatInput::FreeForAll
                | MatchFormatInput::GrandMelee
                | MatchFormatInput::TeamVsTeam
                | MatchFormatInput::Emperor
                | MatchFormatInput::TwoHeadedGiant
                | MatchFormatInput::AlternatingTeams
                | MatchFormatInput::Ante
                | MatchFormatInput::Planechase
                | MatchFormatInput::Vanguard
                | MatchFormatInput::Archenemy
                | MatchFormatInput::SupervillainRumble
                | MatchFormatInput::ConspiracyDraft => unreachable!(),
            }
        }

        // Setup validation is deliberately completed before replacing the live
        // match so an invalid Commander payload cannot partially mutate state.
        self.initialize_empty_match(config.player_names, starting_life, config.seed);
        self.match_format = config.format;
        self.game
            .set_commander_damage_loss_enabled(config.format.commander_damage_loss_enabled());
        self.game
            .set_commander_damage_loss_threshold(config.format.commander_damage_loss_threshold());
        let free_for_all_profile = match config.format {
            MatchFormatInput::FreeForAll => Some(config.free_for_all.unwrap_or_default()),
            MatchFormatInput::Planechase if player_count > 2 => {
                Some(FreeForAllOptionsInput::default())
            }
            MatchFormatInput::SupervillainRumble
            | MatchFormatInput::ConspiracyDraft
            | MatchFormatInput::CommanderDraft => Some(FreeForAllOptionsInput::default()),
            _ => None,
        };
        if config.format == MatchFormatInput::GrandMelee {
            self.game.enable_grand_melee()?;
        }
        if config.format == MatchFormatInput::TeamVsTeam {
            let teams = config
                .teams
                .as_ref()
                .expect("validated Team vs. Team blocks")
                .iter()
                .map(|team| {
                    team.iter()
                        .copied()
                        .map(PlayerId::from_index)
                        .collect::<Vec<_>>()
                })
                .collect();
            self.game.enable_team_vs_team(teams)?;
        }
        if config.format == MatchFormatInput::Emperor {
            let teams = config
                .teams
                .as_ref()
                .expect("validated Emperor team blocks")
                .iter()
                .map(|team| {
                    team.iter()
                        .copied()
                        .map(PlayerId::from_index)
                        .collect::<Vec<_>>()
                })
                .collect();
            self.game.enable_emperor(teams)?;
        }
        if config.format == MatchFormatInput::TwoHeadedGiant {
            let teams = config
                .teams
                .as_ref()
                .expect("validated Two-Headed Giant team blocks")
                .iter()
                .map(|team| {
                    team.iter()
                        .copied()
                        .map(PlayerId::from_index)
                        .collect::<Vec<_>>()
                })
                .collect();
            self.game.enable_two_headed_giant(teams)?;
        }
        if config.format == MatchFormatInput::AlternatingTeams {
            let teams = config
                .teams
                .as_ref()
                .expect("validated Alternating Teams team blocks")
                .iter()
                .map(|team| {
                    team.iter()
                        .copied()
                        .map(PlayerId::from_index)
                        .collect::<Vec<_>>()
                })
                .collect();
            let options = config.free_for_all.unwrap_or(FreeForAllOptionsInput {
                attack: FreeForAllAttackInput::MultiplePlayers,
                range_of_influence: Some(2),
                deploy_creatures: false,
            });
            let attack = match options.attack {
                FreeForAllAttackInput::Left => ironsmith::FreeForAllAttackOption::Left,
                FreeForAllAttackInput::Right => ironsmith::FreeForAllAttackOption::Right,
                FreeForAllAttackInput::MultiplePlayers => {
                    ironsmith::FreeForAllAttackOption::MultiplePlayers
                }
            };
            self.game.enable_alternating_teams(
                teams,
                attack,
                options.range_of_influence,
                options.deploy_creatures,
            )?;
        }
        if let Some(options) = free_for_all_profile {
            let attack = match options.attack {
                FreeForAllAttackInput::Left => ironsmith::FreeForAllAttackOption::Left,
                FreeForAllAttackInput::Right => ironsmith::FreeForAllAttackOption::Right,
                FreeForAllAttackInput::MultiplePlayers => {
                    ironsmith::FreeForAllAttackOption::MultiplePlayers
                }
            };
            self.game
                .enable_free_for_all(attack, options.range_of_influence)?;
        }
        // CR 103.2: whoever the lobby seated first has no claim on the first
        // turn. The multiplayer profiles above already drew their starting seat
        // while randomizing seating, so only the remaining formats need this.
        if !self.game.starting_player_is_profile_chosen() {
            match config.starting_player {
                Some(seat) if usize::from(seat) < player_count => {
                    self.game.set_starting_player(PlayerId::from_index(seat));
                }
                Some(_) => return Err("starting player is not a seat in this match".to_string()),
                None => {
                    self.game.randomize_starting_player();
                }
            }
        }
        let hidden_manifests = config.hidden_deck_manifests.unwrap_or_default();
        let hidden_draw_reveal_players = self.hidden_draw_reveal_players_for_setup(
            &hidden_manifests,
            config.public_decklists.as_deref(),
            config.commanders.as_deref(),
        );
        let hidden_splice_players = self.hidden_splice_players_for_setup(
            &hidden_manifests,
            config.public_decklists.as_deref(),
            config.commanders.as_deref(),
        );
        let hidden_hand_event_reveal_players = self.hidden_hand_event_reveal_players_for_setup(
            &hidden_manifests,
            config.public_decklists.as_deref(),
            config.commanders.as_deref(),
        );

        if let Some(decks) = config.decks {
            if decks.len() != self.game.players.len() {
                return Err("deck count must match number of players in game".to_string());
            }
            if hidden_manifests.is_empty() {
                self.populate_explicit_libraries(&decks)?;
            } else {
                self.populate_libraries_with_hidden_manifests(&decks, &hidden_manifests)?;
            }
        } else {
            self.populate_demo_libraries()?;
        }

        let mut sideboards = config
            .sideboards
            .unwrap_or_else(|| vec![Vec::new(); self.game.players.len()]);
        if let Some(selections) = prepared_conspiracies.as_ref() {
            for (owner, cards) in selections {
                let sideboard = sideboards
                    .get_mut(usize::from(owner.0))
                    .ok_or_else(|| "invalid conspiracy owner".to_string())?;
                for setup in cards {
                    let Some(position) = sideboard
                        .iter()
                        .position(|name| name.trim().eq_ignore_ascii_case(setup.definition.name()))
                    else {
                        return Err("selected conspiracy disappeared from its drafted sideboard"
                            .to_string());
                    };
                    sideboard.remove(position);
                }
            }
        }
        if !sideboards.is_empty() {
            if sideboards.len() != self.game.players.len() {
                return Err("sideboard count must match number of players in game".to_string());
            }
            self.populate_explicit_sideboards(&sideboards)?;
        }
        if self.match_format == MatchFormatInput::Normal {
            self.populate_hidden_manifest_sideboards(&sideboards, &hidden_manifests);
        }
        self.game
            .set_hidden_draw_reveal_players(hidden_draw_reveal_players);
        self.game.set_hidden_splice_players(hidden_splice_players);
        if let Some(players) = hidden_hand_event_reveal_players {
            self.game.set_hidden_hand_event_reveal_players(players);
        }

        if let Some(commanders) = config.commanders {
            if commanders.len() != self.game.players.len() {
                return Err("commander count must match number of players in game".to_string());
            }
            self.populate_explicit_commanders(&commanders)?;
        }

        self.populate_companion_designations(&prepared_companions)?;

        if self.match_format == MatchFormatInput::Ante {
            let players = self
                .game
                .players
                .iter()
                .map(|player| player.id)
                .collect::<Vec<_>>();
            for player in players {
                self.game.ante_random_library_card(player)?;
            }
        }

        if let Some(planar_decks) = prepared_planar_decks {
            self.install_planar_decks(planar_decks)?;
        }

        if let Some(vanguards) = prepared_vanguards {
            let players = self
                .game
                .players
                .iter()
                .map(|player| player.id)
                .collect::<Vec<_>>();
            self.game
                .enable_vanguard(players.into_iter().zip(vanguards).collect())?;
        }

        if let Some(scheme_decks) = prepared_scheme_decks {
            let variant = match self.match_format {
                MatchFormatInput::Archenemy => ironsmith::game_state::ArchenemyVariant::Default,
                MatchFormatInput::SupervillainRumble => {
                    ironsmith::game_state::ArchenemyVariant::SupervillainRumble
                }
                MatchFormatInput::ArchenemyCommander => {
                    ironsmith::game_state::ArchenemyVariant::Commander
                }
                _ => unreachable!(),
            };
            self.game.enable_archenemy(variant, scheme_decks)?;
        }

        if let Some(conspiracies) = prepared_conspiracies {
            self.game.enable_conspiracy(conspiracies)?;
        }

        self.finish_match_setup(opening_hand_size)
    }

    #[wasm_bindgen(js_name = revealHiddenObject)]
    pub fn reveal_hidden_object(&mut self, input: JsValue) -> Result<JsValue, JsValue> {
        let input: RevealHiddenObjectInput = serde_wasm_bindgen::from_value(input)
            .map_err(|e| JsValue::from_str(&format!("invalid reveal input: {e}")))?;
        let object_id = ObjectId::from_raw(input.object_id);
        let Some(info) = self.game.hidden_card_info(object_id).cloned() else {
            return Err(JsValue::from_str("object is not a hidden card placeholder"));
        };
        if let Some(slot) = input.slot
            && slot != info.slot
        {
            return Err(JsValue::from_str("hidden card slot does not match reveal"));
        }
        if let Some(commitment) = input.commitment.as_deref()
            && commitment != info.commitment
        {
            return Err(JsValue::from_str(
                "hidden card commitment does not match reveal",
            ));
        }
        if input.commitment.as_deref().is_none_or(str::is_empty)
            && hidden_commitment_is_ziffle_position(&info.commitment)
        {
            return Err(JsValue::from_str(
                "hidden ziffle object reveal is missing its commitment",
            ));
        }
        if hidden_original_slot_claimed_by_other_object(
            self.game.hidden_card_entries(),
            info.owner,
            object_id,
            info.slot,
        ) && !hidden_commitment_is_ziffle_position(&info.commitment)
        {
            return Err(JsValue::from_str(
                "hidden card slot is already bound to another object",
            ));
        }
        self.ensure_card_definitions_loaded([input.card_name.as_str()]);
        let definition = self
            .find_card_definition(&input.card_name)
            .cloned()
            .ok_or_else(|| JsValue::from_str(&format!("unknown card name: {}", input.card_name)))?;
        self.validate_hidden_commander_reveal(info.owner, object_id, &definition)
            .map_err(|error| JsValue::from_str(&error))?;
        self.validate_hidden_normal_reveal(info.owner, object_id, &definition)
            .map_err(|error| JsValue::from_str(&error))?;
        self.game
            .register_linked_face_family_from_catalog(&definition, &self.registry);
        self.game
            .reveal_hidden_card_with_definition(object_id, &definition)
            .ok_or_else(|| JsValue::from_str("failed to reveal hidden card"))?;
        self.record_revealed_decklist_color_note(object_id, &input.card_name);
        self.reveal_hidden_card_in_live_continuation_checkpoint(
            info.owner,
            &[info.slot],
            &[info.commitment],
            &definition,
        );
        self.finish_hidden_card_reveal(input.recompute_decision)
    }

    #[wasm_bindgen(js_name = revealHiddenSlot)]
    pub fn reveal_hidden_slot(&mut self, input: JsValue) -> Result<JsValue, JsValue> {
        let input: RevealHiddenSlotInput = serde_wasm_bindgen::from_value(input)
            .map_err(|e| JsValue::from_str(&format!("invalid reveal input: {e}")))?;
        self.reveal_hidden_slot_input(input)
    }

    fn reveal_hidden_slot_input(
        &mut self,
        input: RevealHiddenSlotInput,
    ) -> Result<JsValue, JsValue> {
        let owner = PlayerId::from_index(input.owner);
        // A committed-slot reveal must name the slot's deck commitment: it is
        // what binds the opened card to this placeholder. Matching by slot
        // number alone could pick a ziffle placeholder whose current position
        // happens to equal the slot.
        let Some(commitment) = input.commitment.as_deref().filter(|value| !value.is_empty())
        else {
            return Err(JsValue::from_str(
                "hidden slot reveal is missing its deck commitment",
            ));
        };
        let has_slot = self
            .game
            .hidden_card_entries()
            .any(|(_, info)| info.owner == owner && info.slot == input.slot);
        let Some((&object_id, _info)) = self.game.hidden_card_entries().find(|(_, info)| {
            info.owner == owner && info.slot == input.slot && info.commitment == commitment
        }) else {
            return Err(JsValue::from_str(if has_slot {
                "hidden card commitment does not match reveal"
            } else {
                "hidden slot is not present in this engine"
            }));
        };
        if hidden_original_slot_claimed_by_other_object(
            self.game.hidden_card_entries(),
            owner,
            object_id,
            input.slot,
        ) {
            return Err(JsValue::from_str(
                "hidden card slot is already bound to another object",
            ));
        }
        self.ensure_card_definitions_loaded([input.card_name.as_str()]);
        let definition = self
            .find_card_definition(&input.card_name)
            .cloned()
            .ok_or_else(|| JsValue::from_str(&format!("unknown card name: {}", input.card_name)))?;
        self.validate_hidden_commander_reveal(owner, object_id, &definition)
            .map_err(|error| JsValue::from_str(&error))?;
        self.validate_hidden_normal_reveal(owner, object_id, &definition)
            .map_err(|error| JsValue::from_str(&error))?;
        self.game
            .register_linked_face_family_from_catalog(&definition, &self.registry);
        self.game
            .reveal_hidden_card_with_definition(object_id, &definition)
            .ok_or_else(|| JsValue::from_str("failed to reveal hidden card"))?;
        self.record_revealed_decklist_color_note(object_id, &input.card_name);
        self.reveal_hidden_card_in_live_continuation_checkpoint(
            owner,
            &[input.slot],
            &[input.commitment.unwrap_or_default()],
            &definition,
        );
        self.finish_hidden_card_reveal(input.recompute_decision)
    }

    #[wasm_bindgen(js_name = revealHiddenPosition)]
    pub fn reveal_hidden_position(&mut self, input: JsValue) -> Result<JsValue, JsValue> {
        let input: RevealHiddenPositionInput = serde_wasm_bindgen::from_value(input)
            .map_err(|e| JsValue::from_str(&format!("invalid reveal input: {e}")))?;
        self.ensure_card_definitions_loaded([input.card_name.as_str()]);
        let reveal = self.validate_hidden_position_reveal(&input)?;
        self.apply_validated_hidden_position_reveal(&reveal)?;
        self.finish_hidden_card_reveal(input.recompute_decision)
    }

    #[wasm_bindgen(js_name = revealHiddenPositions)]
    pub fn reveal_hidden_positions(&mut self, input: JsValue) -> Result<JsValue, JsValue> {
        let input: RevealHiddenPositionsInput = serde_wasm_bindgen::from_value(input)
            .map_err(|e| JsValue::from_str(&format!("invalid batch reveal input: {e}")))?;
        if input.reveals.is_empty() {
            return self.snapshot();
        }
        self.ensure_card_definitions_loaded(
            input.reveals.iter().map(|reveal| reveal.card_name.as_str()),
        );
        let mut seen_objects = HashSet::new();
        let mut reveals = Vec::with_capacity(input.reveals.len());
        for reveal_input in &input.reveals {
            let reveal = self.validate_hidden_position_reveal(reveal_input)?;
            if !seen_objects.insert(reveal.object_id) {
                return Err(JsValue::from_str(
                    "batch hidden position reveal targets the same object more than once",
                ));
            }
            reveals.push(reveal);
        }
        self.validate_hidden_commander_position_reveals(&reveals)
            .map_err(|error| JsValue::from_str(&error))?;
        self.validate_hidden_normal_position_reveals(&reveals)
            .map_err(|error| JsValue::from_str(&error))?;
        for reveal in &reveals {
            self.apply_validated_hidden_position_reveal(reveal)?;
        }
        let recompute_decision = input.recompute_decision
            || input.reveals.iter().any(|reveal| reveal.recompute_decision);
        self.finish_hidden_card_reveal(recompute_decision)
    }

    fn validate_hidden_position_reveal(
        &self,
        input: &RevealHiddenPositionInput,
    ) -> Result<ValidatedHiddenPositionReveal, JsValue> {
        let owner = PlayerId::from_index(input.owner);
        let position_commitment = input.position_commitment.as_deref();
        let explicit_target = if let Some(raw) = input.object_id {
            let requested_id = ObjectId::from_raw(raw);
            // A suspended draw has a new incarnation only in the decision
            // view. Open its retained physical card in the replay checkpoint;
            // the position/commitment checks below still authenticate it.
            let object_id = if self.game.hidden_card_physical_object(requested_id).is_some() { requested_id }
                else { self.pending_decision_game.as_deref()
                    .and_then(|view| view.hidden_card_physical_object(requested_id))
                    .and_then(|(object, _)| self.game.find_object_by_stable_id(object.stable_id))
                    .unwrap_or(requested_id) };
            let Some(info) = self.game.hidden_card_info(object_id).cloned() else {
                return Err(JsValue::from_str(
                    "explicit hidden ziffle object is not present in this engine",
                ));
            };
            if info.owner != owner
                || !hidden_position_reveal_position_matches(
                    &info,
                    input.position,
                    position_commitment,
                )
            {
                return Err(JsValue::from_str(
                    "explicit hidden ziffle object does not match reveal position",
                ));
            }
            Some((object_id, info))
        } else {
            None
        };
        let target = explicit_target.or_else(|| {
            self.game
                .hidden_card_entries()
                .find(|(object_id, info)| {
                    info.owner == owner
                        && self.game.is_hidden_card_placeholder(**object_id)
                        && hidden_position_reveal_position_matches(
                            info,
                            input.position,
                            position_commitment,
                        )
                })
                .map(|(object_id, info)| (*object_id, info.clone()))
        });
        let Some((object_id, info)) = target else {
            return Err(JsValue::from_str(
                "hidden ziffle position is not present in this engine",
            ));
        };
        if !hidden_position_reveal_commitment_matches(&info, position_commitment) {
            return Err(JsValue::from_str(
                "hidden ziffle position commitment does not match reveal",
            ));
        }
        // A placeholder that is still ziffle-committed may only be opened
        // against its ziffle position commitment, never by bare position
        // number (the caller must have proved the position it opens).
        if position_commitment.is_none_or(str::is_empty) {
            if hidden_commitment_is_ziffle_position(&info.commitment)
                || info
                    .public_commitment
                    .as_deref()
                    .is_some_and(hidden_commitment_is_ziffle_position)
            {
                return Err(JsValue::from_str(
                    "hidden ziffle position reveal is missing its position commitment",
                ));
            }
            // Without a position commitment this is a plain committed-slot
            // reveal: it must open the placeholder's own deck commitment.
            let binds_placeholder = match input.commitment.as_deref().filter(|c| !c.is_empty()) {
                Some(commitment) => commitment == info.commitment,
                None => input.original_slot == info.slot,
            };
            if !binds_placeholder {
                return Err(JsValue::from_str(
                    "hidden position reveal does not open the placeholder's committed slot",
                ));
            }
        }
        if hidden_original_slot_claimed_by_other_object(
            self.game.hidden_card_entries(),
            owner,
            object_id,
            input.original_slot,
        ) {
            return Err(JsValue::from_str(
                "hidden card slot is already bound to another object",
            ));
        }
        let zone = info.zone;
        let (public_slot, public_commitment) = public_identity_after_hidden_position_reveal(
            &info,
            input.position,
            input.position_commitment.as_deref(),
        );
        let updated_info = ironsmith::game_state::HiddenCardInfo {
            incarnation: info.incarnation,
            owner,
            zone,
            slot: input.original_slot,
            commitment: input.commitment.clone().unwrap_or_default(),
            origin_slot: info.origin_slot,
            origin_commitment: info.origin_commitment.clone(),
            public_slot,
            public_commitment,
        };
        let definition = self
            .find_card_definition(&input.card_name)
            .cloned()
            .ok_or_else(|| JsValue::from_str(&format!("unknown card name: {}", input.card_name)))?;
        let Some((object, _)) = self.game.hidden_card_physical_object(object_id) else {
            return Err(JsValue::from_str(
                "hidden ziffle object is not present in this engine",
            ));
        };
        // The physical card stays the same while its displayed name can be
        // an alternate face, a face-down overlay, or copied characteristics.
        if object.card.is_some_and(|card| card != definition.card.id) {
            return Err(JsValue::from_str(
                "opened object identity does not match reveal",
            ));
        }
        Ok(ValidatedHiddenPositionReveal {
            input: input.clone(),
            owner,
            object_id,
            updated_info,
            definition,
        })
    }

    fn preserve_verified_position_reveal_in_replay_checkpoints(
        &mut self, reveal: &ValidatedHiddenPositionReveal,
    ) -> Result<(), JsValue> {
        let viewer = self.perspective;
        let public = self.game.hidden_card_physical_object(reveal.object_id)
            .is_some_and(|(_, zone)| zone.is_public())
            && !self.game.physical_card_is_face_down(reveal.object_id)
            && !self.game.is_foretold(reveal.object_id);
        let registry = &self.registry;
        let counters = snapshot_id_counters();
        let install = |checkpoint: &mut ReplayCheckpoint| -> Result<(), JsValue> {
            let info = &reveal.updated_info;
            let commitment = info.public_commitment.as_deref().unwrap_or(&info.commitment);
            let Some((hash, position)) = checkpoint.game.pending_verified_hidden_library_position(info.owner, commitment) else {
                return Ok(());
            };
            checkpoint.id_counters.card = counters.card;
            checkpoint.game.register_linked_face_family_from_catalog(&reveal.definition, registry);
            if public {
                checkpoint.game.queue_verified_hidden_library_public_opening(
                    info.owner, &hash, position, &reveal.definition, Some(info.slot), Some(&info.commitment),
                ).map_err(|error| JsValue::from_str(&error))?;
            } else {
                checkpoint.game.queue_verified_hidden_library_replay_opening(info, &reveal.definition, viewer)
                    .map_err(|error| JsValue::from_str(&error))?;
            }
            Ok(())
        };
        // An open prompt shows its own copy of the game and is answered by
        // replaying from its checkpoint. The card may already exist in both (an
        // ordinary draw), so open it there too or the answer hides it again.
        let open = |game: &mut GameState| {
            let Some((object_id, zone)) = hidden_position_continuation_target(game.hidden_card_entries(),
                reveal.owner, reveal.input.position, reveal.input.position_commitment.as_deref()) else { return };
            if !game.is_hidden_card_placeholder(object_id) { return; }
            game.register_linked_face_family_from_catalog(&reveal.definition, registry);
            if game.reveal_hidden_card_with_definition(object_id, &reveal.definition).is_some() {
                game.set_hidden_card_info(object_id, ironsmith::game_state::HiddenCardInfo { zone, ..reveal.updated_info.clone() });
            }
        };
        if let Some(view) = self.pending_decision_game.as_deref_mut() { open(view); }
        if let Some(replay) = self.pending_replay_action.as_mut() {
            install(&mut replay.checkpoint)?;
            replay.checkpoint.id_counters.card = counters.card;
            open(&mut replay.checkpoint.game);
        }
        if let Some(continuation) = self.pending_live_continuation.as_mut() {
            install(&mut continuation.checkpoint)?;
            continuation.speculative_progress = None;
        }
        for checkpoint in [&mut self.pending_action_checkpoint, &mut self.priority_epoch_checkpoint]
            .into_iter()
            .flatten()
        {
            install(checkpoint)?;
            checkpoint.id_counters.card = counters.card;
            open(&mut checkpoint.game);
        }
        Ok(())
    }

    fn apply_validated_hidden_position_reveal(
        &mut self,
        reveal: &ValidatedHiddenPositionReveal,
    ) -> Result<(), JsValue> {
        self.validate_hidden_commander_reveal(reveal.owner, reveal.object_id, &reveal.definition)
            .map_err(|error| JsValue::from_str(&error))?;
        self.validate_hidden_normal_reveal(reveal.owner, reveal.object_id, &reveal.definition)
            .map_err(|error| JsValue::from_str(&error))?;
        self.game
            .register_linked_face_family_from_catalog(&reveal.definition, &self.registry);
        self.game
            .reveal_hidden_card_with_definition(reveal.object_id, &reveal.definition)
            .ok_or_else(|| JsValue::from_str("opened object identity does not match reveal"))?;
        self.game
            .set_hidden_card_info(reveal.object_id, reveal.updated_info.clone());
        self.record_revealed_decklist_color_note(reveal.object_id, &reveal.input.card_name);
        self.preserve_verified_position_reveal_in_replay_checkpoints(reveal)?;
        self.reveal_hidden_position_in_live_continuation_checkpoint(
            reveal.owner,
            reveal.input.position,
            reveal.input.position_commitment.as_deref(),
            reveal.updated_info.clone(),
            &reveal.definition,
        );
        Ok(())
    }

    /// The hidden cards `player_index` must open publicly at the end of the
    /// match (end-of-match disclosure), as `public_open` requirements.
    ///
    /// Every hidden-tracked card the player owns in its hand, and every
    /// face-down spell or permanent it owns (including those snapshotted when
    /// it left the game, CR 800.4a): the cards that may carry pending
    /// deferred claims (face-down cast kinds, "did not match" answers to
    /// forced filtered reveals). Of its library only the anchors are included:
    /// the durable ziffle ciphertexts of claimed cards that entered it (see
    /// `HiddenLibraryAnchor`), requested by public position with no object id.
    /// The set is derived from public facts only, so it is identical on every
    /// peer; the owner's engine additionally fills in the card names it knows.
    #[wasm_bindgen(js_name = endOfMatchDisclosureRequirements)]
    pub fn end_of_match_disclosure_requirements(
        &self,
        player_index: u8,
    ) -> Result<JsValue, JsValue> {
        let owner = PlayerId::from_index(player_index);
        let requirements: Vec<CryptoRequirementView> = self
            .game
            .end_of_match_disclosure_cards(owner)
            .into_iter()
            .map(|card| {
                let audit_card = HiddenAuditCard {
                    object_id: card.object_id,
                    owner: card.info.owner,
                    zone: card.zone,
                    slot: card.info.slot,
                    commitment: card.info.commitment.clone(),
                    origin_slot: card.info.origin_slot,
                    origin_commitment: card.info.origin_commitment.clone(),
                    public_slot: card.info.public_slot,
                    public_commitment: card.info.public_commitment.clone(),
                    card: card.known_name,
                    face_down: card.face_down,
                    foretold: false,
                };
                let mut requirement = CryptoRequirementView::hidden_open(
                    "public_open",
                    &audit_card,
                    None,
                    "public",
                    if card.anchor_only {
                        "end-of-match disclosure of a claimed card that entered the library"
                    } else {
                        "end-of-match disclosure"
                    },
                );
                if let (true, Some(key)) = (card.anchor_only, card.library_anchor.as_deref()) {
                    // A library anchor names a ciphertext of a verified ziffle
                    // ceremony, not a live object: the opening is located by
                    // its public position commitment, never by object id
                    // (the object that entered the library may since stand
                    // for another physical card).
                    requirement.id = format!("public_open:{}:library_anchor:{key}", owner.index());
                    requirement.object_id = None;
                }
                requirement
            })
            .collect();
        serde_wasm_bindgen::to_value(&requirements).map_err(|e| {
            JsValue::from_str(&format!("failed to serialize disclosure requirements: {e}"))
        })
    }

    /// Verify a player's end-of-match disclosure against this engine's
    /// commitments and obligation ledger. The openings' deck-manifest and
    /// ziffle proofs are verified by the caller first; this binds each
    /// opening to the hidden card it must open and checks that card's
    /// pending claims. Does not change state.
    ///
    /// Returns `{ missing: [objectId], violations: [message] }`: required
    /// cards no opening covers, and openings whose card contradicts a claim.
    #[wasm_bindgen(js_name = verifyEndOfMatchDisclosure)]
    pub fn verify_end_of_match_disclosure(
        &mut self,
        player_index: u8,
        openings: JsValue,
    ) -> Result<JsValue, JsValue> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct DisclosedOpening {
            owner: u8,
            slot: Option<u16>,
            #[serde(default)]
            commitment: Option<String>,
            #[serde(default)]
            position: Option<u16>,
            #[serde(default)]
            position_commitment: Option<String>,
            card: String,
        }
        #[derive(Serialize)]
        struct DisclosureVerification {
            missing: Vec<u64>,
            violations: Vec<String>,
        }
        let openings: Vec<DisclosedOpening> = serde_wasm_bindgen::from_value(openings)
            .map_err(|e| JsValue::from_str(&format!("invalid disclosure openings: {e}")))?;
        let owner = PlayerId::from_index(player_index);
        let mut result = DisclosureVerification {
            missing: Vec::new(),
            violations: Vec::new(),
        };
        if let Some(foreign) = openings.iter().find(|opening| opening.owner != player_index) {
            result.violations.push(format!(
                "end-of-match disclosure of player {} opens a card owned by player {}",
                player_index + 1,
                foreign.owner + 1
            ));
        }
        for card in self.game.end_of_match_disclosure_cards(owner) {
            let info = &card.info;
            let matches_card = |opening: &&DisclosedOpening| {
                // A ziffle-committed card's `slot` is its shuffled position,
                // not a deck slot: only a (proved) position opening binds it.
                let slot_match = !hidden_commitment_is_ziffle_position(&info.commitment)
                    && opening.slot == Some(info.slot)
                    && opening
                        .commitment
                        .as_deref()
                        .is_none_or(|commitment| commitment == info.commitment);
                let position_match = opening.position == Some(info.slot)
                    && opening.position_commitment.as_deref() == Some(info.commitment.as_str());
                let public_match = info.public_slot.is_some()
                    && opening.position == info.public_slot
                    && opening.position_commitment.is_some()
                    && opening.position_commitment.as_deref() == info.public_commitment.as_deref();
                opening.owner == player_index && (slot_match || position_match || public_match)
            };
            let Some(opening) = openings.iter().find(matches_card) else {
                result.missing.push(card.object_id.0);
                continue;
            };
            self.ensure_card_definitions_loaded([opening.card.as_str()]);
            let Some(definition) = self.find_card_definition(&opening.card).cloned() else {
                result
                    .violations
                    .push(format!("end-of-match disclosure names an unknown card: {}", opening.card));
                continue;
            };
            if let Some(violation) = self
                .game
                .end_of_match_disclosure_card_violation(&card, &definition)
            {
                result.violations.push(violation);
            }
        }
        serde_wasm_bindgen::to_value(&result)
            .map_err(|e| JsValue::from_str(&format!("failed to serialize disclosure result: {e}")))
    }

    /// Deferred claims about `player_index`'s hidden cards that only its
    /// end-of-match disclosure can settle. `claimSubjects` and
    /// `libraryAnchors` are public facts (identical on every peer);
    /// `obligations` counts the shared ledger's pending entries about the
    /// player's cards (identical on every peer). A player with any of them
    /// must deliver a verified disclosure; withholding it is a verdict
    /// against that player.
    #[wasm_bindgen(js_name = endOfMatchDisclosureObligations)]
    pub fn end_of_match_disclosure_obligations(&self, player_index: u8) -> Result<JsValue, JsValue> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct DisclosureObligations {
            obligations: usize,
            claim_subjects: usize,
            library_anchors: usize,
        }
        let owner = PlayerId::from_index(player_index);
        let subjects: HashSet<_> = self.game.hidden_claim_subjects().into_iter().collect();
        let live_subjects = self
            .game
            .hidden_card_entries()
            .filter(|(_, info)| info.owner == owner)
            .filter_map(|(id, _)| self.game.object(*id).map(|object| object.stable_id))
            .filter(|stable_id| subjects.contains(stable_id))
            .count();
        let departed_subjects = self
            .game
            .departed_hidden_cards()
            .iter()
            .filter(|departed| departed.info.owner == owner)
            .filter(|departed| subjects.contains(&departed.object.stable_id))
            .count();
        let result = DisclosureObligations {
            // The ledger is shared, so every peer counts the same entries.
            // Claims about a card now face up in a public zone were checked
            // there by every peer and need no disclosure.
            obligations: self
                .game
                .hidden_identity_obligations()
                .iter()
                .filter(|obligation| obligation.owner == owner)
                .filter(|obligation| {
                    !self
                        .game
                        .hidden_identity_obligation_settled_publicly(obligation)
                })
                .count(),
            claim_subjects: live_subjects + departed_subjects,
            library_anchors: self
                .game
                .hidden_library_anchors()
                .iter()
                .filter(|anchor| anchor.owner == owner)
                .count(),
        };
        serde_wasm_bindgen::to_value(&result).map_err(|e| {
            JsValue::from_str(&format!("failed to serialize disclosure obligations: {e}"))
        })
    }

    /// Local metadata for hand hydration and reveal authorization; never a
    /// recovery checkpoint and never authority to reveal another player's card.
    #[wasm_bindgen(js_name = getHiddenCardState)]
    pub fn get_hidden_card_state(&self) -> Result<JsValue, JsValue> {
        self.hidden_card_state().serialize(&serde_wasm_bindgen::Serializer::json_compatible())
            .map_err(|error| JsValue::from_str(&format!("hidden card state encode failed: {error}")))
    }

    /// Read only the identity fields needed by opening verification. This is
    /// not a checkpoint export or an authorization to disclose a card's name.
    #[wasm_bindgen(js_name = getHiddenCardMetadata)]
    pub fn get_hidden_card_metadata(&self, object_id: f64) -> Result<JsValue, JsValue> {
        if !object_id.is_finite() || object_id < 0.0
            || object_id > 9_007_199_254_740_991.0 || object_id.fract() != 0.0 {
            return Ok(JsValue::NULL);
        }
        self.committed_hidden_metadata(ObjectId::from_raw(object_id as u64))
            .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
            .map_err(|error| JsValue::from_str(&format!("hidden metadata encode failed: {error}")))
    }

    /// Return every matching object so duplicate positions remain detectable.
    #[wasm_bindgen(js_name = getHiddenCardMetadataAtPosition)]
    pub fn get_hidden_card_metadata_at_position(
        &self, owner: f64, position: f64, commitment: String,
    ) -> Result<JsValue, JsValue> {
        let result = if owner.is_finite() && owner >= 0.0 && owner <= u8::MAX as f64
            && owner.fract() == 0.0 && position.is_finite() && position >= 0.0
            && position <= u16::MAX as f64 && position.fract() == 0.0 {
            self.committed_hidden_metadata_at_position(owner as u8, position as u16, &commitment)
        } else {
            Vec::new()
        };
        result.serialize(&serde_wasm_bindgen::Serializer::json_compatible())
            .map_err(|error| JsValue::from_str(&format!("hidden metadata encode failed: {error}")))
    }

    /// Whether `object_id` is tracked by the mental-poker layer, who owns it,
    /// and whether this engine can name it (opened here, privately or
    /// publicly). Used to check that a forced public reveal or an
    /// end-of-match disclosure opened every card it had to.
    #[wasm_bindgen(js_name = hiddenCardOpenState)]
    pub fn hidden_card_open_state(&self, object_id: u64) -> Result<JsValue, JsValue> {
        let id = ObjectId::from_raw(object_id);
        let game = self.pending_decision_game.as_deref()
            .filter(|game| game.hidden_card_physical_object(id).is_some()).unwrap_or(&self.game);
        let info = game.hidden_card_info(id);
        #[derive(Serialize)]
        struct HiddenCardOpenState {
            tracked: bool,
            owner: Option<u8>,
            open: bool,
        }
        let state = HiddenCardOpenState {
            tracked: info.is_some(),
            owner: info.map(|info| info.owner.index() as u8),
            open: info.is_some()
                && game.hidden_card_physical_object(id).is_some_and(|(object, _)| object.card.is_some()),
        };
        serde_wasm_bindgen::to_value(&state)
            .map_err(|e| JsValue::from_str(&format!("failed to serialize hidden card state: {e}")))
    }

    /// Whether the rules let `viewer` look at `object_id` in its current zone
    /// (CR 315.7 / 406.3 / 708.5 / 724.4), independent of ownership. Mental-poker
    /// responders use this to decide whether a player may ask for an opening
    /// of a hidden card from visible state alone: an owner may not look at its
    /// own card an opponent exiled face down (Gonti, Praetor's Grasp), nor at
    /// a face-down permanent it owns but does not control.
    #[wasm_bindgen(js_name = hiddenObjectViewableBy)]
    pub fn hidden_object_viewable_by(&self, object_id: u64, viewer: u8) -> bool {
        let id = ObjectId::from_raw(object_id);
        let game = self.pending_decision_game.as_deref()
            .filter(|game| game.hidden_card_physical_object(id).is_some()).unwrap_or(&self.game);
        crate::hidden_object_viewable_by_player(
            game,
            id,
            PlayerId::from_index(viewer),
        )
    }

    #[wasm_bindgen(js_name = exportHiddenCardOpening)]
    pub fn export_hidden_card_opening(&self, object_id: u64) -> Result<JsValue, JsValue> {
        let opening = self.hidden_card_opening_export(ObjectId::from_raw(object_id))?;
        serde_wasm_bindgen::to_value(&opening)
            .map_err(|e| JsValue::from_str(&format!("failed to serialize hidden opening: {e}")))
    }

    #[wasm_bindgen(js_name = previewCryptoRequirements)]
    pub fn preview_crypto_requirements(&mut self, command: JsValue) -> Result<JsValue, JsValue> {
        let update = PriorityUpdate::decode(&command)?;
        let typed: UiCommand = serde_wasm_bindgen::from_value(command)
            .map_err(|error| payment_disclosure_error(&format!("invalid preview command: {error}")))?;
        if let Some(requirements) = self.blind_exile_opening_requirements(&typed)? {
            // This action opens before any face-dependent proposal. Dispatching
            // a placeholder to discover its requirements would be circular.
            return serde_wasm_bindgen::to_value(&requirements)
                .map_err(|error| payment_disclosure_error(&error.to_string()));
        }
        let crypto_before = self.capture_crypto_audit_state();
        let mut requirements = self.preview_with_priority_policy(typed, update)?;
        prepare_preview_public_move_openings(&mut requirements, &crypto_before);
        for requirement in &mut requirements {
            if requirement.requirement_type == "public_open" && requirement.from.is_some()
                && requirement.public_commitment.as_deref().or(requirement.commitment.as_deref())
                    .is_some_and(|commitment| self.game.pending_verified_hidden_library_position(
                        PlayerId::from_index(requirement.owner), commitment,
                    ).is_some())
            {
                requirement.timing = Some("pre".into());
            }
        }
        serde_wasm_bindgen::to_value(&requirements).map_err(|e| {
            JsValue::from_str(&format!("failed to serialize crypto requirements: {e}"))
        })
    }

    #[wasm_bindgen(js_name = injectTranscriptRandomSeeds)]
    pub fn inject_transcript_random_seeds(&mut self, input: JsValue) -> Result<(), JsValue> {
        let input: TranscriptRandomSeedsInput = serde_wasm_bindgen::from_value(input)
            .map_err(|e| JsValue::from_str(&format!("invalid random seed input: {e}")))?;
        let mut seeds = Vec::with_capacity(input.seeds.len());
        for seed in input.seeds {
            let normalized = seed.trim().trim_start_matches("0x");
            let trimmed = if normalized.len() > 16 {
                &normalized[normalized.len() - 16..]
            } else {
                normalized
            };
            let value = u64::from_str_radix(trimmed, 16)
                .map_err(|e| JsValue::from_str(&format!("invalid random seed hex: {e}")))?;
            seeds.push(value);
        }
        self.game.queue_transcript_random_seeds(seeds);
        for shuffle in input.library_shuffles {
            if shuffle.before_order.is_empty()
                || shuffle.before_order.len() != shuffle.after_order.len()
            {
                continue;
            }
            self.game.queue_transcript_library_shuffle_order(
                PlayerId::from_index(shuffle.owner),
                shuffle
                    .before_order
                    .into_iter()
                    .map(ObjectId::from_raw)
                    .collect(),
                shuffle
                    .after_order
                    .into_iter()
                    .map(ObjectId::from_raw)
                    .collect(),
            );
        }
        Ok(())
    }

    fn queue_verified_hidden_library_epoch_input(
        &mut self,
        input: VerifiedHiddenLibraryEpochInput,
    ) -> Result<(), String> {
        let random_count_before = input.random_count_before
            .unwrap_or_else(|| self.game.irreversible_random_count());
        let install = |game: &GameState| game.queue_verified_hidden_library_epoch(
            PlayerId::from_index(input.owner), input.deck_hash.clone(), input.count,
            random_count_before, input.expected_inputs.clone(),
        );
        install(&self.game)?;
        // Nested decisions restore their pre-instruction game before replay.
        // Put the same counter-indexed schedule into those roots as well, so
        // shuffle-then-draw and interrupted resolution use the verified epoch.
        if let Some(replay) = self.pending_replay_action.as_ref() {
            install(&replay.checkpoint.game)?;
        }
        if let Some(continuation) = self.pending_live_continuation.as_mut() {
            install(&continuation.checkpoint.game)?;
            // A cached "no" branch may already contain the preview shuffle.
            // Re-execute it with the verified anonymous identities installed.
            continuation.speculative_progress = None;
        }
        if let Some(checkpoint) = self.pending_action_checkpoint.as_ref() {
            install(&checkpoint.game)?;
        }
        if let Some(checkpoint) = self.priority_epoch_checkpoint.as_ref() {
            install(&checkpoint.game)?;
        }
        Ok(())
    }

    /// Install the public identity of a cryptographically verified shuffled
    /// deck before replaying its command. No old-to-new permutation is accepted.
    #[wasm_bindgen(js_name = queueVerifiedHiddenLibraryEpoch)]
    pub fn queue_verified_hidden_library_epoch(&mut self, input: JsValue) -> Result<(), JsValue> {
        let input: VerifiedHiddenLibraryEpochInput = serde_wasm_bindgen::from_value(input)
            .map_err(|e| JsValue::from_str(&format!("invalid verified library epoch: {e}")))?;
        self.queue_verified_hidden_library_epoch_input(input)
            .map_err(|error| JsValue::from_str(&error))
    }

    fn pending_verified_hidden_library_position_metadata(
        &self, input: &VerifiedHiddenLibraryPositionInput,
    ) -> Option<PendingVerifiedHiddenLibraryPositionMetadata> {
        let commitment = format!("ziffle:{}:{}", input.deck_hash, input.position);
        self.game.pending_verified_hidden_library_position(PlayerId::from_index(input.owner), &commitment)?;
        Some(PendingVerifiedHiddenLibraryPositionMetadata {
            owner: input.owner, zone: "library", slot: input.position, commitment: commitment.clone(),
            public_slot: input.position, public_commitment: commitment.clone(),
            origin_slot: input.position, origin_commitment: commitment,
        })
    }

    #[wasm_bindgen(js_name = pendingVerifiedHiddenLibraryPosition)]
    pub fn pending_verified_hidden_library_position(&self, input: JsValue) -> Result<JsValue, JsValue> {
        let input: VerifiedHiddenLibraryPositionInput = serde_wasm_bindgen::from_value(input)
            .map_err(|e| JsValue::from_str(&format!("invalid pending library position: {e}")))?;
        match self.pending_verified_hidden_library_position_metadata(&input) {
            Some(metadata) => serde_wasm_bindgen::to_value(&metadata)
                .map_err(|e| JsValue::from_str(&format!("failed to serialize pending library position: {e}"))),
            None => Ok(JsValue::NULL),
        }
    }

    fn queue_verified_hidden_library_opening_input(
        &mut self, input: VerifiedHiddenLibraryOpeningInput,
    ) -> Result<(), String> {
        self.ensure_card_definitions_loaded([input.card_name.as_str()]);
        let definition = self.find_card_definition(&input.card_name).cloned()
            .ok_or_else(|| format!("unknown verified library opening card: {}", input.card_name))?;
        self.game.register_linked_face_family_from_catalog(&definition, &self.registry);
        let registry = &self.registry;
        let install = |game: &GameState| game.queue_verified_hidden_library_public_opening(
            PlayerId::from_index(input.owner), &input.deck_hash, input.position, &definition,
            input.original_slot, input.commitment.as_deref(),
        );
        install(&self.game)?;
        let counters = snapshot_id_counters();
        let install_checkpoint = |checkpoint: &mut ReplayCheckpoint| -> Result<(), String> {
            checkpoint.id_counters.card = counters.card;
            checkpoint.game.register_linked_face_family_from_catalog(&definition, registry);
            install(&checkpoint.game)
        };
        if let Some(replay) = self.pending_replay_action.as_mut() { install_checkpoint(&mut replay.checkpoint)?; }
        if let Some(continuation) = self.pending_live_continuation.as_mut() {
            install_checkpoint(&mut continuation.checkpoint)?;
            continuation.speculative_progress = None;
        }
        if let Some(checkpoint) = self.pending_action_checkpoint.as_mut() { install_checkpoint(checkpoint)?; }
        if let Some(checkpoint) = self.priority_epoch_checkpoint.as_mut() { install_checkpoint(checkpoint)?; }
        Ok(())
    }

    /// Queue a proof-verified public opening of a position created later in
    /// this command. Private openings must continue through the ordinary API.
    #[wasm_bindgen(js_name = queueVerifiedHiddenLibraryOpening)]
    pub fn queue_verified_hidden_library_opening(&mut self, input: JsValue) -> Result<(), JsValue> {
        let input: VerifiedHiddenLibraryOpeningInput = serde_wasm_bindgen::from_value(input)
            .map_err(|e| JsValue::from_str(&format!("invalid verified library opening: {e}")))?;
        self.queue_verified_hidden_library_opening_input(input)
            .map_err(|error| JsValue::from_str(&error))
    }

    fn reseal_verified_hidden_library_shuffle(
        &mut self,
        input: ApplyHiddenLibraryShuffleInput,
    ) -> Result<(), JsValue> {
        let owner = PlayerId::from_index(input.owner);
        let current_library = self
            .game
            .player(owner)
            .ok_or_else(|| JsValue::from_str("hidden shuffle owner is not present"))?
            .library
            .clone();
        // Index `p` of `order` is the object at ziffle position `p` of the verified
        // deck. The verified deck can be smaller than the current library when the
        // effect shuffled all but some cards and then reinserted them (Mystical
        // Tutor, Worldly Tutor, Imperial Seal: the searched card is excluded from
        // the shuffle), and it can name cards that left the library after the
        // shuffle in the same action (mulligan draws, shuffle-then-draw).
        let order: Vec<ObjectId> = if input.after_order.is_empty() {
            current_library.to_vec()
        } else {
            input
                .after_order
                .iter()
                .copied()
                .map(ObjectId::from_raw)
                .map(|object_id| {
                    self.game
                        .current_object_id_after_zone_change(object_id)
                        .unwrap_or(object_id)
                })
                .collect()
        };
        let mut seen = HashSet::new();
        for object_id in order.iter().copied() {
            if !seen.insert(object_id) {
                return Err(JsValue::from_str(
                    "hidden shuffle order contains duplicate cards",
                ));
            }
        }
        if order.len() > u16::MAX as usize + 1 {
            return Err(JsValue::from_str("hidden shuffle library is too large"));
        }
        let current_library_set = current_library.iter().copied().collect::<HashSet<_>>();
        if !input.after_order.is_empty() {
            // Library cards outside the verified deck were not part of this
            // shuffle. They keep their already-verified hidden commitments and
            // ziffle positions, so they must be tracked hidden cards of the owner;
            // anything else means the proof does not account for the library.
            for object_id in current_library.iter().copied() {
                if seen.contains(&object_id) {
                    continue;
                }
                let covered_elsewhere = self
                    .game
                    .hidden_card_info(object_id)
                    .is_some_and(|info| info.owner == owner);
                if !covered_elsewhere {
                    return Err(JsValue::from_str(
                        "verified hidden shuffle order does not cover the current library",
                    ));
                }
            }
            if input.enforce_library_order.unwrap_or(true) {
                // Re-sequence the covered cards to the verified order while the
                // excluded (reinserted) cards keep their current library index.
                let mut covered_in_order = order
                    .iter()
                    .copied()
                    .filter(|object_id| current_library_set.contains(object_id));
                let reordered_library = current_library
                    .iter()
                    .copied()
                    .map(|object_id| {
                        if seen.contains(&object_id) {
                            covered_in_order.next().unwrap_or(object_id)
                        } else {
                            object_id
                        }
                    })
                    .collect::<Vec<_>>();
                if let Some(player) = self.game.player_mut(owner) {
                    player.library = reordered_library.into();
                }
            }
        }
        for (position, object_id) in order.iter().copied().enumerate() {
            let in_library = current_library_set.contains(&object_id);
            let Some(zone) = self.game.object(object_id).map(|object| object.zone) else {
                if in_library {
                    return Err(JsValue::from_str("hidden shuffle card is not present"));
                }
                // A card that left the library after the shuffle and no longer
                // exists (e.g. ceased to exist) has nothing left to reseal.
                continue;
            };
            let Some(info) = self.game.hidden_card_info(object_id).cloned() else {
                if zone.is_hidden()
                    && self
                        .game
                        .object(object_id)
                        .is_some_and(|object| object.card.is_some() && object.owner == owner)
                {
                    if let Some(object) = self.game.object_mut(object_id) {
                        object.redact_to_hidden_card();
                    }
                    self.game.set_hidden_card_info(
                        object_id,
                        ironsmith::game_state::HiddenCardInfo {
                incarnation: Some(0),
                            owner,
                            zone,
                            slot: position as u16,
                            commitment: format!("ziffle:{}:{}", input.deck_hash, position),
                            origin_slot: None,
                            origin_commitment: None,
                            public_slot: Some(position as u16),
                            public_commitment: Some(format!(
                                "ziffle:{}:{}",
                                input.deck_hash, position
                            )),
                        },
                    );
                    continue;
                }
                if !in_library {
                    // Left the library after the shuffle and is no longer a
                    // tracked hidden card (already opened publicly): nothing to
                    // re-pin.
                    continue;
                }
                return Err(JsValue::from_str(&format!(
                    "cannot reseal library shuffle with non-hidden card {} at position {}",
                    object_id.0, position
                )));
            };
            if info.owner != owner {
                return Err(JsValue::from_str("hidden shuffle library owner mismatch"));
            }
            if zone.is_hidden()
                && self
                    .game
                    .object(object_id)
                    .is_some_and(|object| object.card.is_some())
                && let Some(object) = self.game.object_mut(object_id)
            {
                object.redact_to_hidden_card();
            }
            self.game.set_hidden_card_info(
                object_id,
                ironsmith::game_state::HiddenCardInfo {
                incarnation: Some(0),
                    owner,
                    zone,
                    origin_slot: None,
                    origin_commitment: None,
                    public_slot: Some(position as u16),
                    public_commitment: Some(format!("ziffle:{}:{}", input.deck_hash, position)),
                    ..info
                },
            );
        }
        Ok(())
    }

    #[wasm_bindgen(js_name = applyVerifiedHiddenLibraryShuffle)]
    pub fn apply_verified_hidden_library_shuffle(
        &mut self,
        input: JsValue,
    ) -> Result<JsValue, JsValue> {
        let input: ApplyHiddenLibraryShuffleInput = serde_wasm_bindgen::from_value(input)
            .map_err(|e| JsValue::from_str(&format!("invalid hidden shuffle input: {e}")))?;
        self.reseal_verified_hidden_library_shuffle(input)?;
        self.last_crypto_requirements.clear();
        self.pending_crypto_audit_before = None;
        self.recompute_ui_decision()?;
        self.snapshot()
    }

    fn hidden_card_opening_export(
        &self,
        object_id: ObjectId,
    ) -> Result<HiddenCardOpeningExport, JsValue> {
        let game = self.pending_decision_game.as_deref()
            .filter(|game| game.hidden_card_physical_object(object_id).is_some()).unwrap_or(&self.game);
        let info = game
            .hidden_card_info(object_id)
            .ok_or_else(|| JsValue::from_str("object is not tracked as a hidden card"))?;
        let (object, _) = game
            .hidden_card_physical_object(object_id)
            .ok_or_else(|| JsValue::from_str("hidden card object is not present"))?;
        let Some(card_id) = object.card else {
            return Err(JsValue::from_str("hidden card is not open in this engine"));
        };
        let definition = self.registry.get_by_id(card_id)
            .ok_or_else(|| JsValue::from_str("opened physical card definition is not present"))?;
        Ok(HiddenCardOpeningExport {
            object_id: object_id.0,
            owner: info.owner.index() as u8,
            slot: info.slot,
            card: definition.name().to_string(),
            commitment: info.commitment.clone(),
            origin_slot: info.origin_slot,
            origin_commitment: info.origin_commitment.clone(),
            public_slot: info.public_slot,
            public_commitment: info.public_commitment.clone(),
        })
    }

    #[wasm_bindgen(js_name = validateMatchConfig)]
    pub fn validate_match_config(&mut self, config: JsValue) -> Result<JsValue, JsValue> {
        let companion_selections: CompanionSelectionsInput =
            serde_wasm_bindgen::from_value(config.clone())
                .map_err(|e| JsValue::from_str(&format!("invalid companion match config: {e}")))?;
        let sticker_selections: StickerSheetSelectionsInput =
            serde_wasm_bindgen::from_value(config.clone())
                .map_err(|e| JsValue::from_str(&format!("invalid sticker sheet match config: {e}")))?;
        let config: MatchSetupInput = serde_wasm_bindgen::from_value(config)
            .map_err(|e| JsValue::from_str(&format!("invalid match config: {e}")))?;
        self.validate_companion_setup(&config, companion_selections.companions.as_deref())
            .map_err(|error| JsValue::from_str(&error))?;
        self.validate_sticker_sheet_pools(
            sticker_selections.sticker_sheets.as_deref().unwrap_or(&[]),
            config.player_names.len(),
            config.format,
        )
        .map_err(|error| JsValue::from_str(&error))?;
        let validation = self.validate_match_setup_input(&config)?;
        serde_wasm_bindgen::to_value(&validation)
            .map_err(|e| JsValue::from_str(&format!("failed to serialize match validation: {e}")))
    }

    #[wasm_bindgen(js_name = setDeferredManaOptions)]
    pub fn set_deferred_mana_options(&mut self, enabled: bool) {
        self.defer_mana_options = enabled;
        self.cached_snapshot = None;
    }

    /// Capture the exact request separately from the checkpoint: checkpoints do
    /// not retain the pending payment decision. This is read-only UI analysis.
    #[wasm_bindgen(js_name = exportManaPaymentOptionsRequest)]
    pub fn export_mana_payment_options_request(&self, request_hash: &str, plan_id: &str) -> Result<String, JsValue> {
        let request = match self.pending_decision.as_ref() {
            Some(DecisionContext::ManaPayment(context))
                if context.plan.request_hash.to_string() == request_hash
                    && context.plan.id.to_string() == plan_id => Some(&context.request),
            _ => None,
        };
        serde_json::to_string(&request)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    #[wasm_bindgen(js_name = getPaymentActivationOptions)]
    pub fn get_payment_activation_options(&self, request_json: &str) -> Result<JsValue, JsValue> {
        let mut request: Option<ironsmith::mana_payment::ManaPaymentRequest> =
            serde_json::from_str(request_json)
                .map_err(|error| JsValue::from_str(&error.to_string()))?;
        let result = request.as_mut().map(|request| mana_payment_options_view(&self.game, request))
            .transpose().map_err(|error| JsValue::from_str(&format!("payment options incomplete: {error}")))?;
        serde_wasm_bindgen::to_value(&result)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    /// Return a JS object snapshot of public game state.
    #[wasm_bindgen]
    pub fn snapshot(&mut self) -> Result<JsValue, JsValue> {
        if let Some(error) = self.game.verified_hidden_library_epoch_error() {
            return Err(JsValue::from_str(&error));
        }
        // Each pass still needs the audit delta. Build the presentation and
        // consume battlefield transitions only once at the end of the batch.
        if self.previewing_crypto_requirements || self.deferring_priority_snapshot {
            // Continuous permissions can introduce visibility requirements.
            // Keep that rules boundary even when no display is requested.
            self.prepare_snapshot_continuous_state()
                .map_err(|error| payment_disclosure_error(&format!("crypto preview refresh failed: {error}")))?;
            if let Some(before) = self.pending_crypto_audit_before.take() {
                self.update_crypto_requirements_from(before);
            }
            return Ok(JsValue::NULL);
        }
        let snapshot_started_at = PerfTimer::start();
        self.prepare_snapshot_continuous_state()
            .map_err(|error| JsValue::from_str(&format!("snapshot refresh failed: {error}")))?;
        #[cfg(target_arch = "wasm32")]
        let automation_snapshot = self.automation_snapshot;
        self.refresh_priority_presentation_unless_automating()
            .map_err(|error| JsValue::from_str(&format!("priority timing refresh failed: {error}")))?;
        let pending_cast_stack_id = self
            .priority_state
            .pending_cast
            .as_ref()
            .map(|p| p.stack_id);
        let cancelable = self.is_cancelable();
        let undo_land_stable_id = self.visible_undo_land_stable_id(cancelable);
        let mana_payment_view = self.current_mana_payment_view_checked()
            .map_err(|error| JsValue::from_str(&format!("payment options incomplete: {error}")))?;
        let cache_key = self.snapshot_cache_key(
            pending_cast_stack_id,
            cancelable,
            undo_land_stable_id,
            &mana_payment_view,
        );
        #[cfg(target_arch = "wasm32")]
        if !automation_snapshot && self.pending_decision_game.is_none() && !self.game.has_ui_battlefield_transitions()
            && self.pending_crypto_audit_before.is_none()
            && let Some(cached) = self.cached_snapshot.as_ref()
            && cached.key == cache_key
        {
            self.last_snapshot_perf = Some(cached.perf.clone());
            return Ok(cached.value.clone());
        }
        self.snapshot_serial = self.snapshot_serial.saturating_add(1);
        let snapshot_id = self.snapshot_serial;
        let transitions_started_at = PerfTimer::start();
        let battlefield_transitions =
            battlefield_transition_snapshots(self.game.take_ui_battlefield_transitions());
        let had_battlefield_transitions = !battlefield_transitions.is_empty();
        #[cfg(not(target_arch = "wasm32"))]
        let _ = had_battlefield_transitions;
        let battlefield_transition_ms = transitions_started_at.elapsed_ms();
        let build_started_at = PerfTimer::start();
        if let Some(before) = self.pending_crypto_audit_before.take() {
            self.update_crypto_requirements_from(before);
        }
        let mut snap = GameSnapshot::from_game_with_object_view_cache_during_action(
            self.pending_decision_game.as_deref().unwrap_or(&self.game),
            self.perspective,
            self.pending_decision.as_ref(),
            mana_payment_view,
            self.game_over.as_ref(),
            pending_cast_stack_id,
            self.active_resolving_stack_object.clone(),
            battlefield_transitions,
            self.active_viewed_cards.as_ref(),
            &self.active_audit_viewed_cards,
            cancelable,
            undo_land_stable_id,
            snapshot_id,
            &self.snapshot_object_view_cache,
            self.static_library_top_visibility_window(),
        );
        self.include_payment_disclosure_views(&mut snap);
        self.withhold_undraftable_turn_ups(snap.decision.as_mut());
        self.apply_hidden_card_memory(&mut snap);
        snap.duel_ai_seat = self.duel_ai.as_ref().map(|ai| ai.0);
        snap.priority_policies = self.priority_policy_views();
        snap.pass_intents = self.pass_intents.keys().copied().collect();
        snap.sticker_sheets = self.sticker_sheet_views();
        snap.loop_shortcut = self
            .loop_shortcut_view()
            .and_then(|view| serde_json::to_value(view).ok());
        self.refresh_loop_offer();
        snap.loop_offer = self
            .loop_offer_view()
            .and_then(|view| serde_json::to_value(view).ok());
        snap.combat_damage_step = combat_damage_step_for_runner(self.runner.as_ref());
        snap.crypto_requirements = self.last_crypto_requirements.clone();
        let snapshot_build_ms = build_started_at.elapsed_ms();
        let pending_insert_started_at = PerfTimer::start();
        insert_pending_stack_object_snapshots(&mut snap, self.pending_trigger_stack_objects());
        let pending_stack_insert_ms = pending_insert_started_at.elapsed_ms();
        let player_count = snap.players.len();
        let battlefield_size = snap.battlefield_size;
        let stack_size = snap.stack_size;
        let encode_started_at = PerfTimer::start();
        #[cfg(target_arch = "wasm32")]
        let encoded = self
            .snapshot_js_encoding_cache
            .encode_snapshot(&snap)
            .map_err(|e| JsValue::from_str(&format!("snapshot encode failed: {e:?}")))?;
        #[cfg(not(target_arch = "wasm32"))]
        let encoded = JsValue::NULL;
        let snapshot_encode_ms = encode_started_at.elapsed_ms();
        let total_snapshot_ms = snapshot_started_at.elapsed_ms();
        let perf = SnapshotPerfMetrics {
            snapshot_id,
            battlefield_transition_ms,
            snapshot_build_ms,
            pending_stack_insert_ms,
            snapshot_encode_ms,
            total_snapshot_ms,
            player_count,
            battlefield_size,
            stack_size,
        };
        self.last_snapshot_perf = Some(perf.clone());
        #[cfg(target_arch = "wasm32")]
        if !automation_snapshot && self.pending_decision_game.is_none() && !had_battlefield_transitions
            && self.pending_crypto_audit_before.is_none() {
            self.cached_snapshot = Some(CachedSnapshot {
                key: cache_key,
                value: encoded.clone(),
                perf,
            });
        } else {
            self.cached_snapshot = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = cache_key;
            self.cached_snapshot = None;
        }
        Ok(encoded)
    }

    /// Return the current UI state from the selected player perspective.
    #[wasm_bindgen(js_name = uiState)]
    pub fn ui_state(&mut self) -> Result<JsValue, JsValue> {
        if self.pending_puzzle_start {
            self.finish_puzzle_setup()?;
        }
        self.recompute_stale_priority_decision()?;
        self.snapshot()
    }

    #[wasm_bindgen(js_name = lastSnapshotPerf)]
    pub fn last_snapshot_perf_js(&self) -> Result<JsValue, JsValue> {
        serde_wasm_bindgen::to_value(&self.last_snapshot_perf)
            .map_err(|e| JsValue::from_str(&format!("lastSnapshotPerf encode failed: {e}")))
    }

    #[wasm_bindgen(js_name = lastDispatchPerf)]
    pub fn last_dispatch_perf_js(&self) -> Result<JsValue, JsValue> {
        serde_wasm_bindgen::to_value(&self.last_dispatch_perf)
            .map_err(|e| JsValue::from_str(&format!("lastDispatchPerf encode failed: {e}")))
    }

    #[wasm_bindgen(js_name = lastWorkCounters)]
    pub fn last_work_counters_js(&self) -> Result<JsValue, JsValue> {
        serde_wasm_bindgen::to_value(&self.game.work_counters())
            .map_err(|e| JsValue::from_str(&format!("lastWorkCounters encode failed: {e}")))
    }

    /// Return counters for the most recent `plan_mana_payment` call.
    /// This is diagnostic-only and is safe to call after any dispatch.
    #[wasm_bindgen(js_name = lastManaPaymentPerf)]
    pub fn last_mana_payment_perf_js(&self) -> Result<JsValue, JsValue> {
        serde_wasm_bindgen::to_value(&ironsmith::mana_payment::last_mana_payment_perf())
            .map_err(|e| JsValue::from_str(&format!("lastManaPaymentPerf encode failed: {e}")))
    }

    #[wasm_bindgen(js_name = lastReplayExecutionPerf)]
    pub fn last_replay_execution_perf_js(&self) -> Result<JsValue, JsValue> {
        serde_wasm_bindgen::to_value(&self.last_replay_execution_perf)
            .map_err(|e| JsValue::from_str(&format!("lastReplayExecutionPerf encode failed: {e}")))
    }

    #[wasm_bindgen(js_name = lastAdvanceUntilDecisionPerf)]
    pub fn last_advance_until_decision_perf_js(&self) -> Result<JsValue, JsValue> {
        serde_wasm_bindgen::to_value(&self.last_advance_until_decision_perf).map_err(|e| {
            JsValue::from_str(&format!("lastAdvanceUntilDecisionPerf encode failed: {e}"))
        })
    }

    /// Number of cards currently available in the registry.
    #[wasm_bindgen(js_name = registrySize)]
    pub fn registry_size(&self) -> usize {
        self.registry.len()
    }

    /// Incremental generated-registry preload status.
    #[wasm_bindgen(js_name = preloadRegistryStatus)]
    pub fn preload_registry_status(&self) -> Result<JsValue, JsValue> {
        // Fidelity coverage is precomputed during the build pipeline, so this is
        // effectively complete immediately.
        let total = CardRegistry::generated_parser_semantic_scored_count();
        let status = RegistryPreloadStatus {
            loaded: total,
            cursor: total,
            total,
            done: true,
        };
        serde_wasm_bindgen::to_value(&status)
            .map_err(|e| JsValue::from_str(&format!("preloadRegistryStatus encode failed: {e}")))
    }

    /// Parse/register the next batch of generated cards for startup warmup.
    #[wasm_bindgen(js_name = preloadRegistryChunk)]
    pub fn preload_registry_chunk(&mut self, _chunk_size: usize) -> Result<JsValue, JsValue> {
        self.preload_registry_status()
    }

    /// Plan payments only for the card currently requested by an inspector.
    #[wasm_bindgen(js_name = inspectorActions)]
    pub fn inspector_actions(&self, object_id: u64, requested_ability: Option<usize>) -> Result<JsValue, JsValue> {
        self.inspector_actions_with(object_id, requested_ability, &mut |request| {
            use ironsmith::mana_payment::{check_mana_payment, ManaPaymentFailure};
            // Greying out an ability needs the yes/no, never the plan, so this
            // asks for existence rather than the best payment.
            match check_mana_payment(&self.game, request) {
                Ok(()) => Some(true),
                Err(ManaPaymentFailure::NoLegalPlan) => Some(false),
                Err(_) => None,
            }
        })
    }

    /// Optional, deferred presentation analysis; never part of publishing a snapshot.
    #[wasm_bindgen(js_name = previewHandManaCosts)]
    pub fn preview_hand_mana_costs(&self, snapshot_id: u64) -> Result<JsValue, JsValue> {
        if snapshot_id != self.snapshot_serial {
            return Ok(JsValue::NULL);
        }
        let game = self.pending_decision_game.as_deref().unwrap_or(&self.game);
        let prices = self
            .snapshot_object_view_cache
            .preview_visible_hand_mana_costs(game, self.perspective);
        #[derive(Serialize)]
        struct Preview<T> {
            snapshot_id: u64,
            perspective: u8,
            prices: T,
        }
        serde_wasm_bindgen::to_value(&Preview {
            snapshot_id,
            perspective: self.perspective.0,
            prices,
        })
        .map_err(|e| JsValue::from_str(&format!("hand mana costs encode failed: {e}")))
    }

    /// Return a detailed, human-readable object snapshot for inspector UI.
    #[wasm_bindgen(js_name = objectDetails)]
    pub fn object_details(&self, object_id: u64) -> Result<JsValue, JsValue> {
        let object_id = ObjectId::from_raw(object_id);
        let game = self.pending_decision_game.as_deref()
            .filter(|game| game.object(object_id).is_some()).unwrap_or(&self.game);
        if game.is_face_down_conspiracy(object_id)
            && !game.physical_card_viewable_by(object_id, self.perspective)
        {
            return Err(JsValue::from_str(
                "a face-down conspiracy may be inspected only by its controller",
            ));
        }
        if game.is_face_down(object_id)
            && game.object(object_id).is_some_and(|card| card.zone == Zone::Exile)
            && !object_visible_to_perspective(game, self.perspective, self.active_viewed_cards.as_ref(), object_id)
            && !self.payment_disclosure_source_view().is_some_and(|view| view.contains_object(game, object_id))
        {
            return Err(JsValue::from_str("this face-down exiled card cannot be inspected"));
        }
        let definition = game
            .object(object_id)
            .and_then(|object| object.card)
            .and_then(|card_id| self.registry.get_by_id(card_id));
        let details = build_object_details_snapshot(game, object_id, definition)
            .ok_or_else(|| JsValue::from_str(&format!("unknown object id: {}", object_id.0)))?;
        serde_wasm_bindgen::to_value(&details)
            .map_err(|e| JsValue::from_str(&format!("objectDetails encode failed: {e}")))
    }

    /// Read a public object's current mana value from its characteristic snapshot.
    ///
    /// Any face-up object in a public zone (CR 400.2) may be inspected: an
    /// exiled modal double-faced card has its front face's mana value (CR 712.8).
    #[wasm_bindgen(js_name = objectManaValue)]
    pub fn object_mana_value(&self, object_id: u64) -> Result<u32, JsValue> {
        let id = ObjectId::from_raw(object_id);
        if !self.game.object(id).is_some_and(|object| {
            object.zone == Zone::Battlefield
                || (object.zone.is_public() && !self.game.is_face_down(id))
        }) {
            return Err(JsValue::from_str("Mana value inspection requires a public object"));
        }
        ironsmith::snapshot::ObjectSnapshot::try_from_object_id(&self.game, id)
            .map_err(|error| JsValue::from_str(&error.to_string()))?
            .map(|object| object.mana_value())
            .ok_or_else(|| JsValue::from_str(&format!("unknown object id: {object_id}")))
    }

    /// Read the active goaded designation of a battlefield object.
    #[wasm_bindgen(js_name = objectGoaded)]
    pub fn object_goaded(&self, object_id: u64) -> Result<bool, JsValue> {
        let id = ObjectId::from_raw(object_id);
        if !self.game.object(id).is_some_and(|object| object.zone == Zone::Battlefield) {
            return Err(JsValue::from_str("Goad inspection requires a battlefield object"));
        }
        Ok(self.game.is_goaded(id))
    }

    /// Report both-face identity and the back-face state of a battlefield object.
    #[wasm_bindgen(js_name = objectTransformState)]
    pub fn object_transform_state(&self, object_id: u64) -> Result<JsValue, JsValue> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct TransformState {
            double_faced: bool,
            transformed: bool,
        }

        let id = ObjectId::from_raw(object_id);
        let object = self.game.object(id).filter(|object| object.zone == Zone::Battlefield)
            .ok_or_else(|| JsValue::from_str("Transform state requires a battlefield object"))?;
        serde_wasm_bindgen::to_value(&TransformState {
            double_faced: object.linked_face_layout == ironsmith::card::LinkedFaceLayout::TransformLike
                && (object.other_face.is_some() || object.other_face_name.is_some()),
            transformed: self.game.is_transformed_permanent(id),
        }).map_err(|error| JsValue::from_str(&error.to_string()))
    }

    /// Inspect the active venture marker for one player.
    #[wasm_bindgen(js_name = playerDungeon)]
    pub fn player_dungeon(&self, player_index: u8) -> Result<JsValue, JsValue> {
        #[derive(serde::Serialize)]
        struct Progress<'a> {
            dungeon: &'a str,
            room: &'a str,
        }

        let player = PlayerId::from_index(player_index);
        if self.game.player(player).is_none() {
            return Err(JsValue::from_str("invalid player index"));
        }
        let progress = self.game.active_dungeon(player).map(|marker| Progress {
            dungeon: &marker.dungeon_name,
            room: &marker.room_name,
        });
        serde_wasm_bindgen::to_value(&progress)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    /// Return game snapshot as pretty JSON.
    #[wasm_bindgen(js_name = snapshotJson)]
    pub fn snapshot_json(&mut self) -> Result<String, JsValue> {
        self.snapshot_json_for_host()
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    /// Return locally-known card name suggestions from the generated registry.
    #[wasm_bindgen(js_name = autocompleteCardNames)]
    pub fn autocomplete_card_names(
        &self,
        query: String,
        limit: Option<usize>,
    ) -> Result<JsValue, JsValue> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return serde_wasm_bindgen::to_value(&Vec::<String>::new()).map_err(|e| {
                JsValue::from_str(&format!("autocompleteCardNames encode failed: {e}"))
            });
        }

        let query_lower = trimmed.to_lowercase();
        let capped_limit = limit.unwrap_or(5).clamp(1, 25);
        let threshold = self.semantic_threshold;
        let mut matches = Self::autocomplete_name_corpus()
            .iter()
            .filter_map(|(name, lower)| {
                let rank = if lower == &query_lower {
                    0u8
                } else if lower.starts_with(&query_lower) {
                    1
                } else if lower
                    .split_whitespace()
                    .any(|word| word.starts_with(&query_lower))
                {
                    2
                } else if lower.contains(&query_lower) {
                    3
                } else {
                    return None;
                };

                if threshold > 0.0
                    && let Some(score) = self.semantic_score_for_name(name.as_str())
                    && score < threshold
                {
                    return None;
                }

                Some((rank, name.len(), name))
            })
            .collect::<Vec<_>>();
        matches.sort_unstable_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.cmp(right.2))
        });
        let suggestions: Vec<String> = matches
            .into_iter()
            .take(capped_limit)
            .map(|(_, _, name)| name.clone())
            .collect();

        serde_wasm_bindgen::to_value(&suggestions)
            .map_err(|e| JsValue::from_str(&format!("autocompleteCardNames encode failed: {e}")))
    }

    /// Decklist entries whose circled-color note does not fit their card: a
    /// card that circles colors as its owner builds the deck ("Cryptic Spires
    /// ({W}{B})") needs exactly that many, and no other card takes a note.
    /// Unknown names are not reported here; card loading reports them.
    #[wasm_bindgen(js_name = deckColorNoteIssues)]
    pub fn deck_color_note_issues(&mut self, names: JsValue) -> Result<JsValue, JsValue> {
        let names: Vec<String> = serde_wasm_bindgen::from_value(names)
            .map_err(|e| JsValue::from_str(&format!("invalid card name list: {e}")))?;
        self.ensure_card_definitions_loaded(names.iter().map(String::as_str));
        let mut seen = HashSet::new();
        let mut issues = Vec::new();
        for name in &names {
            let written = name.trim();
            if !seen.insert(written.to_ascii_lowercase()) {
                continue;
            }
            let Some(definition) = self.find_card_definition(written) else {
                continue;
            };
            let (_, note) = ironsmith::game_state::split_deck_construction_color_note(written);
            if let Some(error) = ironsmith::game_state::deck_construction_color_note_error(
                definition.name(),
                &definition.abilities,
                note,
            ) {
                issues.push(DeckColorNoteIssue {
                    card_name: written.to_string(),
                    error,
                });
            }
        }
        serde_wasm_bindgen::to_value(&issues)
            .map_err(|e| JsValue::from_str(&format!("failed to serialize deck note issues: {e}")))
    }

    /// Return whether the query resolves to a locally known card name.
    #[wasm_bindgen(js_name = isKnownCardName)]
    pub fn is_known_card_name(&mut self, query: String) -> bool {
        self.is_known_card_name_query(query.trim())
    }

    fn valid_name_for_choice(&mut self, text: &ironsmith::decisions::context::TextInputContext, value: &str) -> bool {
        text.allows_card_name(self.pending_decision_game.as_deref().unwrap_or(&self.game), value)
            && (ironsmith::cards::is_oracle_card_name(value) || self.is_known_card_name_query(value))
    }

    #[wasm_bindgen(js_name = getSuggestedCardNameChoice)]
    pub fn get_suggested_card_name_choice(&self) -> Option<String> {
        let Some(DecisionContext::TextInput(text)) = &self.pending_decision else { return None };
        text.first_legal_card_name(self.pending_decision_game.as_deref().unwrap_or(&self.game))
    }

    #[wasm_bindgen(js_name = isLegalCardNameChoice)]
    pub fn is_legal_card_name_choice(&mut self, value: String) -> bool {
        let Some(DecisionContext::TextInput(text)) = self.pending_decision.clone() else { return false };
        self.valid_name_for_choice(&text, value.trim())
    }

    /// Set a player's life total.
    #[wasm_bindgen(js_name = setLife)]
    pub fn set_life(&mut self, player_index: u8, life: i32) -> Result<(), JsValue> {
        let player_id = PlayerId::from_index(player_index);
        let Some(player) = self.game.player_mut(player_id) else {
            return Err(JsValue::from_str("invalid player index"));
        };
        player.life = life;
        self.refresh_after_puzzle_edit()
    }

    /// Add a signed life delta (negative = damage, positive = gain).
    #[wasm_bindgen(js_name = addLifeDelta)]
    pub fn add_life_delta(&mut self, player_index: u8, delta: i32) -> Result<(), JsValue> {
        let player_id = PlayerId::from_index(player_index);
        let Some(player) = self.game.player_mut(player_id) else {
            return Err(JsValue::from_str("invalid player index"));
        };
        player.life += delta;
        self.refresh_after_puzzle_edit()
    }

    /// Mark a player as having forfeited the match.
    #[wasm_bindgen(js_name = forfeitPlayer)]
    pub fn forfeit_player(&mut self, player_index: u8) -> Result<JsValue, JsValue> {
        let player_id = PlayerId::from_index(player_index);
        // Integrity guard (defense-in-depth): the engine must never mutate a match
        // that is already decided, and must never re-forfeit a player who is no
        // longer in the game. Authorization that a forfeit is legitimate lives in
        // the protocol layer (live receive-gate + transcript verifier); these checks
        // only ensure a forfeit cannot rewrite a finished or already-eliminated
        // result. No legitimate flow forfeits post-game or double-forfeits, so a
        // caller that hits either case is rejected.
        if self.game_over.is_some() {
            return Err(JsValue::from_str(
                "cannot forfeit a player after the game is already decided",
            ));
        }
        let Some(player) = self.game.player(player_id) else {
            return Err(JsValue::from_str("invalid player index"));
        };
        if !player.is_in_game() {
            return Err(JsValue::from_str(
                "cannot forfeit a player who is no longer in the game",
            ));
        }

        // A suspended resolution is replayed from the final pass, not from
        // the speculative board displayed at the unanswered prompt.
        let resolving = self.pending_live_continuation.take_if(|live| {
            let (passes, seats) = live.checkpoint.priority_state.priority_tracker_snapshot();
            matches!(
                live.root,
                PendingPriorityContinuation::ApplyResponse(PriorityResponse::PriorityAction(
                    LegalAction::PassPriority
                ))
            ) && passes + 1 >= seats && !live.checkpoint.game.stack.is_empty()
        });
        if let Some(live) = &resolving {
            self.restore_replay_checkpoint(&live.checkpoint);
        } else if self.priority_state.pending_cast.as_ref().is_some_and(|cast| cast.caster == player_id) {
            self.priority_state.rollback_action(&mut self.game);
        }
        let depart = |game: &mut GameState| {
            game.mark_player_lost(player_id).map_err(|error| {
                JsValue::from_str(&format!("player departure execution incomplete: {error}"))
            })
        };
        depart(&mut self.game)?;
        self.clear_stale_decision_views();
        self.priority_grants.remove(&player_index);
        self.pass_intents.clear();
        self.cached_snapshot = None;

        let remaining: Vec<_> = self
            .game
            .players
            .iter()
            .filter(|candidate| candidate.is_in_game())
            .map(|candidate| candidate.id)
            .collect();
        let result = if remaining.is_empty() {
            Some(GameResult::Draw)
        } else if remaining.len() == 1 {
            Some(GameResult::Winner(remaining[0]))
        } else {
            None
        };
        if let Some(result) = result {
            self.record_game_result(result);
        }

        if let Some(mut live) = resolving {
            let old_top = live.checkpoint.game.stack.last().expect("checked above");
            if self.game_over.is_none() && self.game.stack.last().is_some_and(|top| {
                top.object_id == old_top.object_id && top.ability_id == old_top.ability_id
            }) {
                // Preserve the passes that already started resolution. Replaying
                // the final pass updates the count of surviving players.
                live.answers.retain(|(seat, _)| *seat != player_id);
                live.checkpoint = self.capture_replay_checkpoint_tagged("departure");
                self.pending_live_continuation = Some(live);
                return self.refresh_live_continuation();
            }
            // Abandon only the removed object. CR 117.3b gives the active
            // player priority, even if another seat was the last passer.
            self.priority_state.reset_for_new_priority_window(&mut self.game);
        } else {
            self.priority_state.player_left_game(&self.game);
            if self.game_over.is_none() && self.priority_state.pending_cast.is_some() {
                // A later cancellation must not bring the departed player back.
                if let Some(checkpoint) = self.priority_state.checkpoint.as_mut() {
                    depart(checkpoint)?;
                }
                if let Some(checkpoint) = self.pending_action_checkpoint.as_mut() {
                    depart(&mut checkpoint.game)?;
                    checkpoint.priority_state.player_left_game(&checkpoint.game);
                }
                let mut dm = WasmReplayDecisionMaker::new(&[]);
                match self.priority_state.resume_cast_targets_after_departure(
                    &mut self.game,
                    &mut self.trigger_queue,
                    player_id,
                    &mut dm,
                ) {
                    Ok(Some(progress)) => {
                        return self.finish_live_priority_dispatch(progress, None, None);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        // A departure can also make the proposal impossible.
                        if let Some(checkpoint) = self.pending_action_checkpoint.take() {
                            return self.rollback_live_action_chain_to_checkpoint(
                                checkpoint, &error, &self.game.clone(),
                            );
                        }
                        if !self.priority_state.rollback_action(&mut self.game) {
                            return Err(runtime_execution_error(&format!("resume targeting: {error}")));
                        }
                    }
                }
            }
        }
        self.recompute_ui_decision()?;
        self.snapshot()
    }

    /// Queue a forced die result for deterministic test harness scenarios.
    #[wasm_bindgen(js_name = forceNextDieRoll)]
    pub fn force_next_die_roll(&mut self, result: u32) {
        self.game.force_next_die_roll(result);
        if let Some(checkpoint) = self.priority_epoch_checkpoint.as_mut() {
            checkpoint.game.force_next_die_roll(result);
        }
        if let Some(action) = self.pending_replay_action.as_mut() {
            action.checkpoint.game.force_next_die_roll(result);
        }
        if let Some(checkpoint) = self.pending_action_checkpoint.as_mut() {
            checkpoint.game.force_next_die_roll(result);
        }
        if let Some(continuation) = self.pending_live_continuation.as_mut() {
            continuation.checkpoint.game.force_next_die_roll(result);
        }
    }

    /// Queue the physical face of the next coin flip in a deterministic fixture.
    #[wasm_bindgen(js_name = forceNextCoinFlip)]
    pub fn force_next_coin_flip(&mut self, heads: bool) {
        let face = if heads {
            ironsmith::CoinFace::Heads
        } else {
            ironsmith::CoinFace::Tails
        };
        self.game.force_next_coin_flip(face);
        if let Some(checkpoint) = self.priority_epoch_checkpoint.as_mut() {
            checkpoint.game.force_next_coin_flip(face);
        }
        if let Some(action) = self.pending_replay_action.as_mut() {
            action.checkpoint.game.force_next_coin_flip(face);
        }
        if let Some(checkpoint) = self.pending_action_checkpoint.as_mut() {
            checkpoint.game.force_next_coin_flip(face);
        }
        if let Some(continuation) = self.pending_live_continuation.as_mut() {
            continuation.checkpoint.game.force_next_coin_flip(face);
        }
    }

    #[wasm_bindgen(js_name = setDaytime)]
    pub fn set_daytime(&mut self, daytime: bool) -> Result<JsValue, JsValue> {
        self.game.set_daytime(daytime);
        if let Some(checkpoint) = self.priority_epoch_checkpoint.as_mut() {
            checkpoint.game.set_daytime(daytime);
        }
        if let Some(action) = self.pending_replay_action.as_mut() {
            action.checkpoint.game.set_daytime(daytime);
        }
        if let Some(checkpoint) = self.pending_action_checkpoint.as_mut() {
            checkpoint.game.set_daytime(daytime);
        }
        if let Some(continuation) = self.pending_live_continuation.as_mut() {
            continuation.checkpoint.game.set_daytime(daytime);
        }
        self.recompute_ui_decision()?;
        self.snapshot()
    }

    #[wasm_bindgen(js_name = isDaytime)]
    pub fn is_daytime(&self) -> bool {
        self.game.is_daytime()
    }

    #[wasm_bindgen(js_name = hasDayNight)]
    pub fn has_day_night(&self) -> bool {
        self.game.has_day_night()
    }

    /// Draw one card for a player.
    #[wasm_bindgen(js_name = drawCard)]
    pub fn draw_card(&mut self, player_index: u8) -> Result<usize, JsValue> {
        let player_id = PlayerId::from_index(player_index);
        if self.game.player(player_id).is_none() {
            return Err(JsValue::from_str("invalid player index"));
        }
        let drawn = self.game.draw_cards(player_id, 1);
        self.recompute_ui_decision()?;
        Ok(drawn.len())
    }

    /// Move a hand card onto the battlefield with the shared morph-style
    /// face-down overlay. This is used by ported test harnesses that set up a
    /// cast result directly when the UI has no payable cast action exposed.
    #[wasm_bindgen(js_name = moveHandCardToBattlefieldFaceDown)]
    pub fn move_hand_card_to_battlefield_face_down(
        &mut self,
        player_index: u8,
        object_id: u64,
        ward_generic_cost: u8,
    ) -> Result<u64, JsValue> {
        let player_id = PlayerId::from_index(player_index);
        let id = ObjectId(object_id);
        let object = self
            .game
            .object_mut(id)
            .ok_or_else(|| JsValue::from_str("object not found"))?;
        if object.owner != player_id || object.zone != Zone::Hand {
            return Err(JsValue::from_str("object is not in that player's hand"));
        }
        object.apply_face_down_cast_overlay();
        let new_id = self
            .game
            .move_object(
                id,
                Zone::Battlefield,
                ironsmith::events::cause::EventCause::from_game_rule(),
            )
            .ok_or_else(|| JsValue::from_str("failed to move object to battlefield"))?;
        self.game.set_face_down(new_id);
        self.game.set_summoning_sick(new_id);
        if ward_generic_cost > 0
            && let Some(object) = self.game.object_mut(new_id)
        {
            let mana_cost = ironsmith::mana::ManaCost::from_symbols(vec![
                ironsmith::mana::ManaSymbol::Generic(ward_generic_cost),
            ]);
            object
                .abilities_mut()
                .push(ironsmith::ability::Ability::static_ability(
                    ironsmith::static_abilities::StaticAbility::ward(
                        ironsmith::cost::TotalCost::mana(mana_cost),
                    ),
                ));
        }
        self.recompute_ui_decision()?;
        Ok(new_id.0)
    }

    /// Turn a face-down permanent face up without going through priority action
    /// enumeration. Ported tests use this when the UI has not exposed the
    /// special action because mana was supplied out of band.
    #[wasm_bindgen(js_name = forceTurnFaceUp)]
    pub fn force_turn_face_up(&mut self, player_index: u8, object_id: u64) -> Result<(), JsValue> {
        let player = PlayerId::from_index(player_index);
        let id = ObjectId(object_id);
        let session = RuntimeSavepoint::capture(self);
        let checkpoint = self.capture_replay_checkpoint();
        let mut dm = WasmReplayDecisionMaker::new(&[]);
        let result = self.force_turn_face_up_with_dm(player, id, &mut dm);
        let (pending, viewed_cards, audit_viewed_cards, pending_game) = dm.finish();
        if matches!(result, Err(ForceFaceUpError::PendingChoice)) {
            if let Some(context) = pending {
                session.restore(self);
                        self.pending_decision_game = pending_game;
                self.active_viewed_cards = viewed_cards;
                self.active_audit_viewed_cards = audit_viewed_cards;
                self.pending_decision = Some(context);
                self.runner_pending_decision = false;
                self.pending_replay_action = Some(PendingReplayAction {
                    checkpoint,
                    root: ReplayRoot::ForceTurnFaceUp { player, object: id },
                    nested_answers: Vec::new(),
                });
                self.clear_active_resolving_stack_object();
                return Ok(());
            }
        }
        if let Err(error) = result {
            session.restore(self);
            return Err(JsValue::from_str(&format!("forced face-up failed: {error}")));
        }
        self.active_viewed_cards = viewed_cards;
        self.active_audit_viewed_cards = audit_viewed_cards;
        if let Err(error) = self.recompute_ui_decision() {
            session.restore(self);
            return Err(error);
        }
        Ok(())
    }

    /// Add a specific card by name to a player's hand.
    #[wasm_bindgen(js_name = addCardToHand)]
    pub fn add_card_to_hand(
        &mut self,
        player_index: u8,
        card_name: String,
    ) -> Result<u64, JsValue> {
        let player_id = PlayerId::from_index(player_index);
        if self.game.player(player_id).is_none() {
            return Err(JsValue::from_str("invalid player index"));
        }

        let query = card_name.trim();
        if query.is_empty() {
            return Err(JsValue::from_str("card name cannot be empty"));
        }

        self.ensure_card_definitions_loaded([query]);
        let definition = self.load_compilable_card_definition(query)?;

        let object_id = self.game.create_object_from_catalog_definition(
            &definition,
            &self.registry,
            player_id,
            ironsmith::zone::Zone::Hand,
        );
        self.refresh_after_puzzle_edit()?;
        Ok(object_id.0)
    }

    fn manual_card_zone(definition: &CardDefinition, zone: Zone) -> Zone {
        // An instant or sorcery can never be on the battlefield (CR 304.4,
        // 307.4); asked to put one there, the card goes to that player's hand.
        if zone == Zone::Battlefield && definition.is_spell() && !definition.is_permanent() {
            Zone::Hand
        } else {
            zone
        }
    }

    fn add_card_to_zone_with_dm(
        &mut self,
        player_id: PlayerId,
        definition: &CardDefinition,
        zone: Zone,
        skip_triggers: bool,
        dm: &mut impl DecisionMaker,
    ) -> Result<u64, String> {
        if !dm.awaiting_choice() { self.game.clear_pending_decision_controllers(); }
        let checkpoint = self.capture_replay_checkpoint();
        let result = self.add_card_to_zone_with_dm_inner(player_id, definition, zone, skip_triggers, dm);
        if result.is_err() || dm.awaiting_choice() {
            self.restore_execution_replay_checkpoint(&checkpoint, dm.awaiting_choice());
        }
        result
    }

    fn add_card_to_zone_with_dm_inner(
        &mut self,
        player_id: PlayerId,
        definition: &CardDefinition,
        zone: Zone,
        skip_triggers: bool,
        dm: &mut impl DecisionMaker,
    ) -> Result<u64, String> {
        if zone == Zone::Battlefield {
            let registry = &self.registry;
            let trigger_queue = &mut self.trigger_queue;
            let mut run = |game: &mut GameState| {
                game.register_linked_face_family_from_catalog(definition, registry);
                let temp_id =
                    game.create_object_from_definition(definition, player_id, Zone::Command);
                let receipt = game
                    .move_object_with_etb_processing_with_dm(temp_id, Zone::Battlefield, dm)
                    .map_err(|error| error.to_string())?;
                let entry = manual_entry_original(&receipt, dm)?;
                let entered_id = entry.new_id;
                if !skip_triggers
                    && game
                        .object(entered_id)
                        .is_some_and(|object| object.zone == Zone::Battlefield)
                {
                    observe_session_entry(game, trigger_queue, &entry, Zone::Command, dm)?;
                }
                finish_manual_entry_receipt(game, temp_id, player_id, receipt, dm)?;
                if !skip_triggers {
                    ironsmith::game_loop::try_drain_pending_trigger_events(game, trigger_queue)
                        .map_err(|error| error.to_string())?;
                }
                Ok(entered_id.0)
            };
            return if skip_triggers {
                self.game.with_suppressed_action_observations(run)
            } else {
                run(&mut self.game)
            };
        }
        let object_id = if skip_triggers {
            self.game.create_object_from_catalog_definition(
                definition,
                &self.registry,
                player_id,
                zone,
            )
        } else {
            self.game
                .register_linked_face_family_from_catalog(definition, &self.registry);
            let temp_id =
                self.game
                    .create_object_from_definition(definition, player_id, Zone::Command);
            self.game
                .move_object_by_effect(temp_id, zone)
                .unwrap_or(temp_id)
        };
        if zone == Zone::Command {
            self.game.set_as_commander(object_id, player_id);
        }
        if !skip_triggers {
            ironsmith::game_loop::try_drain_pending_trigger_events(
                &mut self.game,
                &mut self.trigger_queue,
            ).map_err(|error| error.to_string())?;
        }
        Ok(object_id.0)
    }

    /// Add a specific card by name to a player's zone.
    ///
    /// When `skip_triggers` is true the card is placed directly without
    /// processing ETB or other zone-change triggers.
    #[wasm_bindgen(js_name = addCardToZone)]
    pub fn add_card_to_zone(
        &mut self,
        player_index: u8,
        card_name: String,
        zone_name: String,
        skip_triggers: bool,
    ) -> Result<u64, JsValue> {
        let player_id = PlayerId::from_index(player_index);
        if self.game.player(player_id).is_none() {
            return Err(JsValue::from_str("invalid player index"));
        }

        let query = card_name.trim();
        if query.is_empty() {
            return Err(JsValue::from_str("card name cannot be empty"));
        }

        let zone = zone_from_ui_name(&zone_name).map_err(|err| JsValue::from_str(&err))?;
        self.validate_commander_manual_zone_addition(zone)
            .map_err(|error| JsValue::from_str(&error))?;

        self.ensure_card_definitions_loaded([query]);
        let definition = self.load_compilable_card_definition(query)?;
        let zone = Self::manual_card_zone(&definition, zone);

        if zone == Zone::Battlefield && !skip_triggers {
            let checkpoint = self.capture_replay_checkpoint();
            let root = ReplayRoot::AddCardToZone {
                player: player_id,
                card_name: definition.name().to_string(),
                zone,
                skip_triggers,
            };
            let mut replay_dm = WasmReplayDecisionMaker::new(&[]);
            let add_result = self.add_card_to_zone_with_dm(
                player_id,
                &definition,
                zone,
                skip_triggers,
                &mut replay_dm,
            );
            self.prompt_follows_action = replay_dm.prompt_follows_action;
            let (pending_context, viewed_cards, audit_viewed_cards, pending_game) = replay_dm.finish();
            self.active_viewed_cards = viewed_cards;
            self.active_audit_viewed_cards = audit_viewed_cards;

            if let Some(ctx) = pending_context {
                self.restore_replay_checkpoint(&checkpoint);
                self.pending_decision_game = pending_game;
                self.pending_decision = Some(ctx);
                self.runner_pending_decision = false;
                self.pending_replay_action = Some(PendingReplayAction {
                    checkpoint,
                    root,
                    nested_answers: Vec::new(),
                });
                self.clear_active_resolving_stack_object();
                return Ok(0);
            }

            let object_id = add_result.map_err(|err| JsValue::from_str(&err))?;
            self.recompute_ui_decision()?;
            Ok(object_id)
        } else {
            let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
            let object_id = self
                .add_card_to_zone_with_dm(player_id, &definition, zone, skip_triggers, &mut dm)
                .map_err(|err| JsValue::from_str(&err))?;
            self.refresh_after_puzzle_edit()?;
            Ok(object_id)
        }
    }

    /// Add many cards to player zones and recompute UI state once.
    #[wasm_bindgen(js_name = addCardsToZones)]
    pub fn add_cards_to_zones(&mut self, cards_js: JsValue) -> Result<JsValue, JsValue> {
        self.add_cards_to_zones_impl(cards_js, true)
    }

    /// Populate an empty puzzle before running pregame or turn procedures.
    /// This is a setup command, not a state or executable-program importer.
    #[wasm_bindgen(js_name = stagePuzzleCardsToZones)]
    pub fn stage_puzzle_cards_to_zones(&mut self, cards_js: JsValue) -> Result<JsValue, JsValue> {
        if self.runner.is_some() || self.pregame.is_some() || !self.loaded_decks.is_empty()
            || self.pending_decision.is_some() || !self.game.objects_in_deterministic_order().is_empty() {
            return Err(JsValue::from_str("Puzzle staging requires an empty resetEmpty runtime"));
        }
        let ids = self.add_cards_to_zones_impl(cards_js, false)?;
        self.pending_puzzle_start = false;
        Ok(ids)
    }

    /// Install validated planar decks for a puzzle before the first turn.
    #[wasm_bindgen(js_name = stagePuzzlePlanarDecks)]
    pub fn stage_puzzle_planar_decks(&mut self, decks_js: JsValue) -> Result<(), JsValue> {
        if self.runner.is_some() || self.pregame.is_some() || !self.loaded_decks.is_empty()
            || self.pending_decision.is_some() || self.game.planechase.is_some()
        {
            return Err(JsValue::from_str("Planar deck staging requires a resetEmpty puzzle before play"));
        }
        let decks: Vec<Vec<PlanarCardInput>> = serde_wasm_bindgen::from_value(decks_js)
            .map_err(|error| JsValue::from_str(&format!("invalid planar decks: {error}")))?;
        self.ensure_card_definitions_loaded(decks.iter().flatten().map(|card| card.name.as_str()));
        let prepared = self.load_planar_decks_for_setup(&decks, self.game.players.len())
            .map_err(|error| JsValue::from_str(&error))?;
        self.install_planar_decks(prepared).map_err(|error| JsValue::from_str(&error))?;
        self.match_format = MatchFormatInput::Planechase;
        Ok(())
    }

    /// Stage emblems with compiled abilities before the puzzle's first decision.
    #[wasm_bindgen(js_name = stagePuzzleEmblems)]
    pub fn stage_puzzle_emblems(&mut self, emblems_js: JsValue) -> Result<(), JsValue> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct EmblemInput {
            player_index: u8,
            name: String,
            ability_source: String,
        }

        if self.runner.is_some() || self.pregame.is_some() || !self.loaded_decks.is_empty()
            || self.pending_decision.is_some()
        {
            return Err(JsValue::from_str("Emblem staging requires a resetEmpty puzzle before play"));
        }
        let emblems: Vec<EmblemInput> = serde_wasm_bindgen::from_value(emblems_js)
            .map_err(|error| JsValue::from_str(&format!("invalid emblem fixture: {error}")))?;
        self.ensure_card_definitions_loaded(emblems.iter().map(|emblem| emblem.ability_source.as_str()));
        let mut staged = Vec::with_capacity(emblems.len());
        for emblem in emblems {
            let owner = PlayerId::from_index(emblem.player_index);
            if self.game.player(owner).is_none() || emblem.name.trim().is_empty() {
                return Err(JsValue::from_str("invalid emblem fixture owner or name"));
            }
            let definition = self.load_compilable_card_definition(&emblem.ability_source)?;
            let abilities: Vec<_> = definition.abilities.iter()
                .map(|ability| ability.clone().in_zones(vec![Zone::Command]))
                .collect();
            if abilities.is_empty() {
                return Err(JsValue::from_str(&format!("emblem ability source has no abilities: {}", emblem.ability_source)));
            }
            staged.push((owner, emblem.name, abilities));
        }
        for (owner, name, abilities) in staged {
            let id = self.game.new_object_id();
            self.game.add_object(ironsmith::object::Object::new_emblem(id, owner, name, abilities));
        }
        Ok(())
    }

    /// Set the seating order for an empty puzzle, before staging objects.
    #[wasm_bindgen(js_name = setPuzzleTurnOrder)]
    pub fn set_puzzle_turn_order(&mut self, order_js: JsValue) -> Result<(), JsValue> {
        if self.runner.is_some() || self.pregame.is_some() || !self.loaded_decks.is_empty()
            || self.pending_decision.is_some() || !self.game.objects_in_deterministic_order().is_empty() {
            return Err(JsValue::from_str("Puzzle turn order requires an empty resetEmpty runtime"));
        }
        let seats: Vec<u8> = serde_wasm_bindgen::from_value(order_js)
            .map_err(|error| JsValue::from_str(&format!("invalid puzzle turn order: {error}")))?;
        let order: Vec<PlayerId> = seats.into_iter().map(PlayerId::from_index).collect();
        if order.len() != self.game.players.len()
            || order.first() != Some(&self.game.turn.active_player)
            || self.game.players.iter().any(|player| !order.contains(&player.id))
        {
            return Err(JsValue::from_str("Puzzle turn order must list each seat once, starting with the active player"));
        }
        self.game.turn_store.turn_order = order;
        Ok(())
    }

    fn add_cards_to_zones_impl(&mut self, cards_js: JsValue, recompute: bool) -> Result<JsValue, JsValue> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct AddCardToZoneInput {
            player_index: u8,
            card_name: String,
            zone_name: String,
            #[serde(default = "default_skip_triggers")]
            skip_triggers: bool,
            #[serde(default)]
            tapped: bool,
        }

        struct ValidatedAddCardToZone {
            player_id: PlayerId,
            definition_index: usize,
            zone: Zone,
            skip_triggers: bool,
            tapped: bool,
        }

        fn default_skip_triggers() -> bool {
            true
        }

        let cards: Vec<AddCardToZoneInput> = serde_wasm_bindgen::from_value(cards_js)
            .map_err(|e| JsValue::from_str(&format!("invalid addCardsToZones payload: {e}")))?;
        if cards.is_empty() {
            return serde_wasm_bindgen::to_value(&Vec::<u64>::new()).map_err(|e| {
                JsValue::from_str(&format!("failed to serialize addCardsToZones result: {e}"))
            });
        }

        let mut definition_queries: Vec<String> = Vec::new();
        for card in &cards {
            let query = card.card_name.trim();
            if query.is_empty() {
                return Err(JsValue::from_str("card name cannot be empty"));
            }
            if !definition_queries
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(query))
            {
                definition_queries.push(query.to_string());
            }
        }

        self.ensure_card_definitions_loaded(definition_queries.iter().map(String::as_str));
        let mut definitions: Vec<(String, CardDefinition)> = Vec::new();
        for query in &definition_queries {
            let definition = self.load_compilable_card_definition(query)?;
            definitions.push((query.clone(), definition));
        }

        let mut validated = Vec::with_capacity(cards.len());
        for card in &cards {
            if !recompute && !card.skip_triggers {
                return Err(JsValue::from_str("Puzzle staging requires skipTriggers"));
            }
            let player_id = PlayerId::from_index(card.player_index);
            if self.game.player(player_id).is_none() {
                return Err(JsValue::from_str("invalid player index"));
            }
            let zone = zone_from_ui_name(&card.zone_name).map_err(|err| JsValue::from_str(&err))?;
            if card.tapped && (recompute || zone != Zone::Battlefield) {
                return Err(JsValue::from_str("Tapped fixtures require puzzle battlefield staging"));
            }
            self.validate_commander_manual_zone_addition(zone)
                .map_err(|error| JsValue::from_str(&error))?;
            if zone == Zone::Battlefield && !card.skip_triggers {
                return Err(JsValue::from_str(
                    "addCardsToZones requires skipTriggers for battlefield cards",
                ));
            }
            let query = card.card_name.trim();
            let definition_index = definitions
                .iter()
                .position(|(candidate, _)| candidate.eq_ignore_ascii_case(query))
                .ok_or_else(|| JsValue::from_str(&format!("unknown card name: {query}")))?;
            validated.push(ValidatedAddCardToZone {
                player_id,
                definition_index,
                zone,
                skip_triggers: card.skip_triggers,
                tapped: card.tapped,
            });
        }

        let mut object_ids = Vec::with_capacity(validated.len());
        let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
        for entry in validated {
            let definition = &definitions[entry.definition_index].1;
            if entry.skip_triggers {
                let object_id = self.game.create_object_from_catalog_definition(
                    definition,
                    &self.registry,
                    entry.player_id,
                    entry.zone,
                );
                if entry.zone == Zone::Command {
                    self.game.set_as_commander(object_id, entry.player_id);
                }
                if entry.tapped {
                    self.game.tap(object_id);
                }
                object_ids.push(object_id.0);
            } else {
                let object_id = self
                    .add_card_to_zone_with_dm(
                        entry.player_id,
                        definition,
                        entry.zone,
                        entry.skip_triggers,
                        &mut dm,
                    )
                    .map_err(|err| JsValue::from_str(&err))?;
                object_ids.push(object_id);
            }
        }
        if recompute { self.refresh_after_puzzle_edit()?; }
        serde_wasm_bindgen::to_value(&object_ids).map_err(|e| {
            JsValue::from_str(&format!("failed to serialize addCardsToZones result: {e}"))
        })
    }

    /// Explicit fixture editing; executable effects remain owned by the runtime.
    #[wasm_bindgen(js_name = addObjectCountersForSetup)]
    pub fn add_object_counters_for_setup(&mut self, object_id: u64, kind: &str, amount: u32) -> Result<(), JsValue> {
        let id = ObjectId::from_raw(object_id);
        if self.game.object(id).is_none() {
            return Err(JsValue::from_str("Counter fixture object does not exist"));
        }
        let counter_type = counter_type_from_preview_name(kind);
        let _ = self.game.add_counters(id, counter_type, amount);
        self.recompute_ui_decision()
    }

    /// Remove one owner's cards from a fixture zone without resolving effects.
    #[wasm_bindgen(js_name = clearPlayerZoneForSetup)]
    pub fn clear_player_zone_for_setup(&mut self, player_index: u8, zone_name: &str) -> Result<(), JsValue> {
        let player = PlayerId::from_index(player_index);
        if self.game.player(player).is_none() {
            return Err(JsValue::from_str("invalid player index"));
        }
        let zone = zone_from_ui_name(zone_name).map_err(|error| JsValue::from_str(&error))?;
        if zone == Zone::Stack {
            return Err(JsValue::from_str("Stack fixtures must resolve through commands"));
        }
        self.validate_commander_manual_zone_addition(zone).map_err(|error| JsValue::from_str(&error))?;
        let ids = self.game.objects_in_deterministic_order().into_iter()
            .filter(|object| object.owner == player && object.zone == zone)
            .map(|object| object.id).collect::<Vec<_>>();
        for id in ids { self.game.remove_object(id); }
        self.recompute_ui_decision()
    }

    /// Set an explicit combat damage assignment for the next combat damage step.
    #[wasm_bindgen(js_name = setCombatDamageAssignment)]
    pub fn set_combat_damage_assignment(
        &mut self,
        attacker_id: u64,
        recipient_id: u64,
        amount: u32,
    ) {
        self.game.set_combat_damage_assignment(
            ObjectId::from_raw(attacker_id),
            ObjectId::from_raw(recipient_id),
            amount,
        );
    }

    /// Return the rules-defined chooser for a creature's combat-damage division.
    #[wasm_bindgen(js_name = combatDamageAssignmentPlayer)]
    pub fn combat_damage_assignment_player(&self, source_id: u64) -> Option<u8> {
        self.game
            .combat_damage_assignment_player(ObjectId::from_raw(source_id))
            .map(|player| player.0)
    }

    /// Set a combat-damage assignment on behalf of the rules-defined chooser.
    #[wasm_bindgen(js_name = setCombatDamageAssignmentForPlayer)]
    pub fn set_combat_damage_assignment_for_player(
        &mut self,
        assigning_player: u8,
        source_id: u64,
        recipient_id: u64,
        amount: u32,
    ) -> Result<(), JsValue> {
        self.game
            .set_combat_damage_assignment_for_player(
                PlayerId(assigning_player),
                ObjectId::from_raw(source_id),
                ObjectId::from_raw(recipient_id),
                amount,
            )
            .map_err(|error| JsValue::from_str(&error))
    }

    /// Record an attacking band for the current combat.
    #[wasm_bindgen(js_name = setAttackingBand)]
    pub fn set_attacking_band(&mut self, member_ids: js_sys::Array) -> Result<(), JsValue> {
        let mut members = Vec::with_capacity(member_ids.length() as usize);
        for value in member_ids.iter() {
            let Some(id) = value.as_f64() else {
                return Err(JsValue::from_str(
                    "attacking band member id must be numeric",
                ));
            };
            members.push(ObjectId::from_raw(id as u64));
        }

        if let Some(runner) = self.runner.as_mut() {
            let result = ironsmith::combat_state::set_attacking_band(
                &self.game,
                runner.combat_mut(),
                members,
            );
            self.game.combat = Some(runner.combat().clone());
            return result.map_err(|err| JsValue::from_str(&err.to_string()));
        }

        let mut combat = self
            .game
            .combat
            .take()
            .ok_or_else(|| JsValue::from_str("no active combat to record attacking band"))?;
        let result = ironsmith::combat_state::set_attacking_band(&self.game, &mut combat, members);
        self.game.combat = Some(combat);
        result.map_err(|err| JsValue::from_str(&err.to_string()))
    }

    /// Draw opening hands for all players.
    #[wasm_bindgen(js_name = drawOpeningHands)]
    pub fn draw_opening_hands(&mut self, cards_per_player: usize) -> Result<(), JsValue> {
        let player_ids: Vec<PlayerId> = self.game.players.iter().map(|p| p.id).collect();
        for player_id in player_ids {
            let _ = self.game.draw_cards(player_id, cards_per_player);
        }
        self.recompute_ui_decision()?;
        Ok(())
    }

    /// Replace game state with demo decks and no battlefield/stack state.
    #[wasm_bindgen(js_name = loadDemoDecks)]
    pub fn load_demo_decks(&mut self) -> Result<(), JsValue> {
        let names: Vec<String> = self.game.players.iter().map(|p| p.name.clone()).collect();
        let starting_life = self.game.players.first().map_or(20, |p| p.life);
        let seed = deterministic_match_seed(
            &names,
            starting_life,
            MatchFormatInput::Normal,
            None,
            None,
            7,
        );
        self.initialize_empty_match(names, starting_life, seed);
        self.populate_demo_libraries()
            .map_err(|error| JsValue::from_str(&error))?;
        self.finish_match_setup(7)
            .map_err(|error| JsValue::from_str(&error))
    }

    /// Load explicit decks by card name. JS format: `string[][]` or
    /// `{ decks: string[][], sideboards?: string[][] }`.
    ///
    /// Deck list index maps to player index.
    /// Returns a JSON object with total and categorized failures:
    /// `{ loaded, failed, failedBelowThreshold, failedToParse }`. Structured
    /// payloads may set `preserveMissingDecks` to keep the existing deck for
    /// players whose submitted list is empty (useful for local deck testing),
    /// or `allowPartialDecks` to continue a local test after unresolved card
    /// names while returning those names in the diagnostics result.
    /// Unknown cards are skipped rather than aborting the entire load.
    #[wasm_bindgen(js_name = loadDecks)]
    pub fn load_decks(&mut self, decks_js: JsValue) -> Result<JsValue, JsValue> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum DeckLoadPayload {
            Decks(Vec<Vec<String>>),
            Structured {
                decks: Vec<Vec<String>>,
                #[serde(default)]
                sideboards: Vec<Vec<String>>,
                #[serde(default, alias = "preserveMissingDecks")]
                preserve_missing_decks: bool,
                #[serde(default, alias = "allowPartialDecks")]
                allow_partial_decks: bool,
                #[serde(default, alias = "stickerSheets")]
                sticker_sheets: Vec<Vec<String>>,
                /// Fresh shuffle seed chosen by the browser before the command
                /// is journaled. Absent only in replay journals that predate it.
                #[serde(default)]
                seed: Option<u32>,
            },
        }

        let payload: DeckLoadPayload = serde_wasm_bindgen::from_value(decks_js)
            .map_err(|e| JsValue::from_str(&format!("invalid decks payload: {e}")))?;
        let (
            mut decks,
            sideboards,
            preserve_missing_decks,
            allow_partial_decks,
            sticker_sheets,
            explicit_seed,
        ) = match payload {
            DeckLoadPayload::Decks(decks) => (decks, Vec::new(), false, false, Vec::new(), None),
            DeckLoadPayload::Structured {
                decks,
                sideboards,
                preserve_missing_decks,
                allow_partial_decks,
                sticker_sheets,
                seed,
            } => (
                decks,
                sideboards,
                preserve_missing_decks,
                allow_partial_decks,
                sticker_sheets,
                seed,
            ),
        };

        if decks.len() != self.game.players.len() {
            return Err(JsValue::from_str(
                "deck count must match number of players in game",
            ));
        }
        if !sideboards.is_empty() && sideboards.len() != self.game.players.len() {
            return Err(JsValue::from_str(
                "sideboard count must match number of players in game",
            ));
        }

        if preserve_missing_decks && self.loaded_decks.len() == decks.len() {
            for (index, deck) in decks.iter_mut().enumerate() {
                if deck.is_empty() && !self.loaded_decks[index].is_empty() {
                    *deck = self.loaded_decks[index].clone();
                }
            }
        }

        let names: Vec<String> = self.game.players.iter().map(|p| p.name.clone()).collect();
        let starting_life = self.game.players.first().map_or(20, |p| p.life);
        // A seed derived only from names, life and deck lists deals the same
        // opening hand every time the same deck is loaded, so browser loads
        // supply a fresh one. The derived seed only serves older journals.
        let seed = explicit_seed.map(u64::from).unwrap_or_else(|| {
            deterministic_match_seed(
                &names,
                starting_life,
                MatchFormatInput::Normal,
                Some(&decks),
                None,
                7,
            )
        });

        let mut loaded: u32 = 0;
        let mut failed: Vec<String> = Vec::new();
        let mut failed_below_threshold: Vec<String> = Vec::new();
        let mut failed_to_parse: Vec<String> = Vec::new();
        let mut accepted_decks = vec![Vec::new(); decks.len()];
        let mut accepted_sideboards = vec![Vec::new(); decks.len()];

        for (player_index, deck) in decks.iter().enumerate() {
            self.ensure_card_definitions_loaded(deck.iter().map(|name| name.as_str()));
            if let Some(sideboard) = sideboards.get(player_index) {
                self.ensure_card_definitions_loaded(sideboard.iter().map(|name| name.as_str()));
            }

            for name in deck {
                if let Some(definition) = self.find_card_definition(name).cloned() {
                    // A normalized MTGO line that resolves to the canonical
                    // registry name is already an exact match.  Do not run
                    // it through the fuzzy semantic gate: generated semantic
                    // scores are intentionally conservative and can reject
                    // valid decklists at the UI's default threshold.
                    if !name.trim().eq_ignore_ascii_case(definition.name())
                        && self.semantic_threshold > 0.0
                        && let Some(score) = self.semantic_score_for_name(definition.name())
                        && score < self.semantic_threshold
                    {
                        failed.push(name.clone());
                        failed_below_threshold.push(name.clone());
                        continue;
                    }
                    accepted_decks[player_index].push(definition.name().to_string());
                    loaded += 1;
                } else {
                    failed.push(name.clone());
                    failed_to_parse.push(name.clone());
                }
            }

            if let Some(sideboard) = sideboards.get(player_index) {
                for name in sideboard {
                    if let Some(definition) = self.find_card_definition(name).cloned() {
                        if !name.trim().eq_ignore_ascii_case(definition.name())
                            && self.semantic_threshold > 0.0
                            && let Some(score) = self.semantic_score_for_name(definition.name())
                            && score < self.semantic_threshold
                        {
                            failed.push(name.clone());
                            failed_below_threshold.push(name.clone());
                            continue;
                        }
                        accepted_sideboards[player_index].push(definition.name().to_string());
                        loaded += 1;
                    } else {
                        failed.push(name.clone());
                        failed_to_parse.push(name.clone());
                    }
                }
            }
        }

        if allow_partial_decks && accepted_decks.iter().any(|deck| deck.len() < 60) {
            // Keep every card that resolved and report the rest, but ensure
            // local test libraries still satisfy normal constructed's
            // 60-card setup requirement. Padding uses only a basic land and
            // is never enabled for normal deck/lobby loads.
            self.ensure_card_definitions_loaded(["Plains"]);
            let fallback = self
                .find_card_definition("Plains")
                .map(|definition| definition.name().to_string())
                .ok_or_else(|| JsValue::from_str("registry has no basic land fallback"))?;
            for deck in &mut accepted_decks {
                while deck.len() < 60 {
                    deck.push(fallback.clone());
                }
            }
        }

        self.validate_normal_constructed_setup(
            names.len(),
            Some(&accepted_decks),
            Some(&accepted_sideboards),
            &[],
        )
        .map_err(|error| JsValue::from_str(&error))?;
        self.validate_sticker_sheet_pools(&sticker_sheets, names.len(), MatchFormatInput::Normal)
            .map_err(|error| JsValue::from_str(&error))?;

        // Loading is a setup transaction: the live match is not replaced until
        // every accepted main deck and sideboard is legal.
        self.initialize_empty_match(names, starting_life, seed);
        self.populate_explicit_libraries(&accepted_decks)?;
        self.populate_explicit_sideboards(&accepted_sideboards)?;

        self.revealed_sticker_sheets.clear();
        self.pending_sticker_sheet_pools =
            (!sticker_sheets.iter().all(Vec::is_empty)).then_some(sticker_sheets);
        let finished = self.finish_match_setup(7);
        self.pending_sticker_sheet_pools = None;
        finished?;

        serde_wasm_bindgen::to_value(&DeckLoadResult {
            loaded,
            failed,
            failed_below_threshold,
            failed_to_parse,
        })
        .map_err(|e| JsValue::from_str(&format!("failed to serialize deck load result: {e}")))
    }

    #[wasm_bindgen(js_name = cardLoadDiagnostics)]
    pub fn card_load_diagnostics(
        &mut self,
        card_name: String,
        error_message: Option<String>,
    ) -> Result<JsValue, JsValue> {
        let diagnostics = self.build_card_load_diagnostics(&card_name, error_message.as_deref());
        serde_wasm_bindgen::to_value(&diagnostics)
            .map_err(|e| JsValue::from_str(&format!("failed to serialize card diagnostics: {e}")))
    }

    #[wasm_bindgen(js_name = sampleLoadedDeckSeed)]
    pub fn sample_loaded_deck_seed(
        &mut self,
        exclude_name: Option<String>,
    ) -> Result<JsValue, JsValue> {
        let seed = self.build_loaded_deck_seed(exclude_name.as_deref())?;
        serde_wasm_bindgen::to_value(&seed)
            .map_err(|e| JsValue::from_str(&format!("failed to serialize custom card seed: {e}")))
    }

    /// Move a small random sample of the loaded deck into visible test zones.
    /// This is intentionally separate from `loadDecks`: normal deck loading
    /// must remain a clean match setup, while local deck tests benefit from a
    /// playable board containing real cards from the selected deck.
    #[wasm_bindgen(js_name = seedLoadedDeckTestPosition)]
    pub fn seed_loaded_deck_test_position(&mut self, player_index: u8) -> Result<JsValue, JsValue> {
        let seed = self.build_loaded_deck_test_position(player_index)?;
        serde_wasm_bindgen::to_value(&seed).map_err(|e| {
            JsValue::from_str(&format!("failed to serialize test position seed: {e}"))
        })
    }

    #[wasm_bindgen(js_name = previewCustomCard)]
    pub fn preview_custom_card(&self, draft_js: JsValue) -> Result<JsValue, JsValue> {
        let draft: CustomCardInput = serde_wasm_bindgen::from_value(draft_js)
            .map_err(|e| JsValue::from_str(&format!("invalid custom card draft: {e}")))?;
        let preview = self.build_custom_card_preview(&draft)?;
        serde_wasm_bindgen::to_value(&preview).map_err(|e| {
            JsValue::from_str(&format!("failed to serialize custom card preview: {e}"))
        })
    }

    #[wasm_bindgen(js_name = createCustomCard)]
    pub fn create_custom_card(&mut self, payload_js: JsValue) -> Result<u64, JsValue> {
        let payload: CreateCustomCardInput = serde_wasm_bindgen::from_value(payload_js)
            .map_err(|e| JsValue::from_str(&format!("invalid custom card payload: {e}")))?;
        let player_id = PlayerId::from_index(payload.player_index);
        if self.game.player(player_id).is_none() {
            return Err(JsValue::from_str("invalid player index"));
        }

        let zone = match payload.zone_name.trim().to_lowercase().as_str() {
            "hand" => ironsmith::zone::Zone::Hand,
            "battlefield" => ironsmith::zone::Zone::Battlefield,
            "graveyard" => ironsmith::zone::Zone::Graveyard,
            "exile" => ironsmith::zone::Zone::Exile,
            "library" => ironsmith::zone::Zone::Library,
            "command" => ironsmith::zone::Zone::Command,
            "sideboard" | "outside_game" | "outside the game" => ironsmith::zone::Zone::OutsideGame,
            other => {
                return Err(JsValue::from_str(&format!("unknown zone: {other}")));
            }
        };
        self.validate_commander_manual_zone_addition(zone)
            .map_err(|error| JsValue::from_str(&error))?;

        if payload.draft.token && zone != Zone::Battlefield {
            return Err(JsValue::from_str("a token can only be put onto the battlefield"));
        }
        let compiled = self.compile_custom_card_faces(&payload.draft)?;
        // A token is not a card: it never joins the card catalog.
        if !payload.draft.token {
            for (index, definition) in compiled.iter().enumerate() {
                if let Some(face) = payload.draft.faces.get(index) {
                    let original = face.original_printed_rules_text.as_ref().or(face.display_oracle_text.as_ref())
                        .or_else(|| face.custom_keyword_identities.is_empty().then_some(&face.oracle_text));
                    if let Some(original) = original {
                        self.original_printed_card_sources.insert(definition.card.id, original.clone());
                    }
                }
                self.registry.register(definition.clone());
                self.game.register_linked_face_definition(definition);
            }
        }
        let Some(front) = compiled.first() else {
            return Err(JsValue::from_str("custom card draft produced no faces"));
        };

        let zone = if payload.draft.token {
            zone
        } else {
            Self::manual_card_zone(front, zone)
        };
        let counter_seed = payload.counter_seed;
        let object_id = if payload.draft.token && payload.skip_triggers {
            let object_id = self.game.create_token_object_from_definition(front, player_id, zone);
            self.recompute_ui_decision()?;
            object_id
        } else if payload.draft.token {
            self.add_definition_to_zone_with_triggers(front, player_id, zone, true)?
        } else if payload.skip_triggers {
            let object_id = self.game.create_object_from_catalog_definition(
                front,
                &self.registry,
                player_id,
                zone,
            );
            if zone == Zone::Command {
                self.game.set_as_commander(object_id, player_id);
            }
            self.recompute_ui_decision()?;
            object_id
        } else {
            let object_id = self.add_definition_to_zone_with_triggers(front, player_id, zone, false)?;
            if zone == Zone::Command {
                self.game.set_as_commander(object_id, player_id);
            }
            object_id
        };

        if payload.draft.layout == CustomCardLayoutInput::Meld {
            let partner = &compiled[1];
            if payload.skip_triggers {
                self.game.create_object_from_catalog_definition(partner, &self.registry, player_id, zone);
                self.recompute_ui_decision()?;
            } else {
                self.add_definition_to_zone_with_triggers(partner, player_id, zone, false)?;
            }
        }

        // The counter lab is an explicit authoring aid.  Battlefield cards use
        // their compiled "enters with" ability; cards placed directly into a
        // non-battlefield zone need this seed so the UI can inspect the same
        // counter snapshot path without changing gameplay rules.
        if let Some(seed) = counter_seed {
            if seed.amount > 0 && (zone != Zone::Battlefield || payload.skip_triggers) {
                let counter_type = counter_type_from_preview_name(&seed.kind);
                let _ = self.game.add_counters(object_id, counter_type, seed.amount);
                self.recompute_ui_decision()?;
            }
        }

        Ok(object_id.0)
    }

    /// Advance to next phase (or next turn if ending phase).
    /// Resets the TurnRunner so it picks up from the new game state.
    #[wasm_bindgen(js_name = advancePhase)]
    pub fn advance_phase(&mut self) -> Result<(), JsValue> {
        ironsmith::turn::advance_step(&mut self.game)
            .map_err(|e| JsValue::from_str(&format!("advance_step failed: {e:?}")))?;
        self.runner = None;
        self.runner_awaiting_priority = false;
        self.runner_pending_decision = false;
        self.recompute_ui_decision()?;
        Ok(())
    }

    /// Move directly into an inserted combat phase without rebuilding from a sync checkpoint.
    #[wasm_bindgen(js_name = enterAdditionalCombatPhase)]
    pub fn enter_additional_combat_phase(&mut self) -> Result<(), JsValue> {
        self.game.turn.phase = ironsmith::game_state::Phase::Combat;
        self.game.turn.step = Some(ironsmith::game_state::Step::BeginCombat);
        self.game.turn.priority_player = Some(self.game.turn.active_player);
        self.runner = None;
        self.runner_awaiting_priority = false;
        self.runner_pending_decision = false;
        self.recompute_ui_decision()?;
        Ok(())
    }

    /// Toggle automatic cleanup discard (random cards).
    #[wasm_bindgen(js_name = setAutoCleanupDiscard)]
    pub fn set_auto_cleanup_discard(&mut self, enabled: bool) {
        self.auto_cleanup_discard = enabled;
    }

    /// Set the semantic similarity threshold for card addition (0..100%, 0 = off).
    #[wasm_bindgen(js_name = setSemanticThreshold)]
    pub fn set_semantic_threshold(&mut self, threshold: f32) {
        self.semantic_threshold = (threshold / 100.0).clamp(0.0, 1.0);
    }

    /// Get the current semantic threshold as percentage points.
    #[wasm_bindgen(js_name = getSemanticThreshold)]
    pub fn get_semantic_threshold(&self) -> f32 {
        self.semantic_threshold * 100.0
    }

    /// Get the semantic score for a specific card. Returns -1.0 if score is unavailable.
    #[wasm_bindgen(js_name = getCardSemanticScore)]
    pub fn get_card_semantic_score(&self, card_name: &str) -> f32 {
        self.semantic_score_for_name(card_name).unwrap_or(-1.0)
    }

    /// Get the count of scored cards meeting the current threshold.
    #[wasm_bindgen(js_name = cardsMeetingThreshold)]
    pub fn cards_meeting_threshold(&self) -> usize {
        if self.semantic_threshold <= 0.0 {
            return CardRegistry::generated_parser_semantic_scored_count();
        }
        let threshold_counts = CardRegistry::generated_parser_semantic_threshold_counts();
        let threshold_index = ((self.semantic_threshold * 100.0).ceil() as usize)
            .clamp(1, threshold_counts.len())
            - 1;
        threshold_counts[threshold_index]
    }

    /// Switch local perspective to the next player.
    #[wasm_bindgen(js_name = switchPerspective)]
    pub fn switch_perspective(&mut self) -> Result<u8, JsValue> {
        let current_index = self
            .game
            .players
            .iter()
            .position(|p| p.id == self.perspective)
            .unwrap_or(0);
        let next_index = (current_index + 1) % self.game.players.len().max(1);
        self.perspective = self.game.players[next_index].id;
        Ok(self.perspective.0)
    }

    /// Set local perspective explicitly.
    #[wasm_bindgen(js_name = setPerspective)]
    pub fn set_perspective(&mut self, player_index: u8) -> Result<(), JsValue> {
        let pid = PlayerId::from_index(player_index);
        if self.game.player(pid).is_none() {
            return Err(JsValue::from_str("invalid player index"));
        }
        self.perspective = pid;
        Ok(())
    }

    /// Decline a resolution payment, or cancel the current pending action chain.
    ///
    /// Rollback preference:
    /// 1. The active user-action checkpoint (start of this spell/ability chain).
    /// 2. The active replay-action checkpoint (for speculative nested prompts).
    /// 3. The priority-epoch checkpoint (start of this priority round).
    ///
    /// This mirrors "take back this action chain" behavior first, while still
    /// preserving the broader epoch rollback as a fallback.
    #[wasm_bindgen(js_name = cancelDecision)]
    pub fn cancel_decision(&mut self) -> Result<JsValue, JsValue> {
        // A resolution payment is a decision within an already committed
        // effect. Cancel declines that payment and continues resolution;
        // restoring the action checkpoint would incorrectly undo the effect.
        if let Some(command) = self.resolution_payment_cancel_command() {
            return self.dispatch_typed_command(command, 0.0);
        }
        if !self.is_cancelable() {
            return Err(JsValue::from_str("current decision cannot be cancelled"));
        }
        self.pass_intents.clear();
        self.cached_snapshot = None;
        let disclosure_epoch_lock = self.priority_epoch_undo_locked_by_disclosure;
        if let Some(checkpoint) = self.pending_action_checkpoint.as_ref().cloned() {
            self.restore_replay_checkpoint(&checkpoint);
        } else if let Some(checkpoint) = self
            .pending_replay_action
            .as_ref()
            .map(|replay| replay.checkpoint.clone())
        {
            self.restore_replay_checkpoint(&checkpoint);
        } else if let Some(epoch) = self.priority_epoch_checkpoint.as_ref().cloned() {
            self.restore_replay_checkpoint(&epoch);
        }
        self.pending_decision = None;
        self.pending_replay_action = None;
        self.pending_action_checkpoint = None;
        self.pending_live_action_root = None;
        self.pending_live_continuation = None;
        self.priority_epoch_has_undoable_action = false;
        self.priority_epoch_undo_locked_by_mana = false;
        self.priority_epoch_undo_locked_by_disclosure = disclosure_epoch_lock;
        self.priority_epoch_undo_land_stable_id = None;
        self.active_viewed_cards = None;
        self.pending_decision_game = None;
        self.active_audit_viewed_cards.clear();
        self.clear_active_resolving_stack_object();
        self.recompute_ui_decision()?;
        self.snapshot()
    }

    /// `dispatch` for a caller that only reads the result to keep automating
    /// (auto-passing priority, default declarations). Game effects are
    /// identical; a deferred priority decision stays pass-only instead of
    /// computing the presentation menu, and the snapshot is not cached.
    #[wasm_bindgen(js_name = dispatchForAutomation)]
    pub fn dispatch_for_automation(&mut self, command: JsValue) -> Result<JsValue, JsValue> {
        let previous = std::mem::replace(&mut self.automation_snapshot, true);
        let result = self.dispatch(command);
        self.automation_snapshot = previous;
        result
    }

    /// Apply a player command for the currently pending decision.
    #[wasm_bindgen]
    pub fn dispatch(&mut self, command: JsValue) -> Result<JsValue, JsValue> {
        let dispatch_started_at = PerfTimer::start();
        self.dispatch_advance_until_decision_perfs.clear();
        let prior_decision_game = self.pending_decision_game.clone();
        let prior_decision = self.pending_decision.clone();
        let decode_started_at = PerfTimer::start();
        let update = PriorityUpdate::decode(&command)?;
        let command: UiCommand = serde_wasm_bindgen::from_value(command)
            .map_err(|error| JsValue::from_str(&format!("invalid command payload: {error}")))?;
        if self.pending_puzzle_start {
            self.finish_puzzle_setup()?;
        }
        let result = self.dispatch_with_priority_policy(command, update, decode_started_at.elapsed_ms());
        if result.is_err() && self.pending_decision_game.is_none() && self.pending_decision.is_some()
            && hash_debug_value(&self.pending_decision) == hash_debug_value(&prior_decision) {
            self.pending_decision_game = prior_decision_game;
        }
        self.finalize_dispatch_perf(dispatch_started_at, result.is_ok());
        result
    }

    fn dispatch_routed_command(&mut self, command: UiCommand, command_decode_ms: f64) -> Result<JsValue, JsValue> {
        // Capture runner submissions before consuming their prompt or clearing
        // its decision view. Late combat validation and snapshot construction
        // belong to the same transaction as applying the response.
        let before = self.runner_pending_decision.then(|| RuntimeSavepoint::capture(self));
        let result = self.dispatch_routed_command_inner(command, command_decode_ms);
        if result.is_err()
            && let Some(before) = before
        {
            before.restore(self);
        }
        result
    }

    fn dispatch_routed_command_inner(&mut self, command: UiCommand, command_decode_ms: f64) -> Result<JsValue, JsValue> {
        let dispatch_started_at = PerfTimer::start();
        self.last_dispatch_perf = None;

        // A face-down cast of a hidden card carries its public cast kind
        // (morph, megamorph, disguise). Record it before the command is
        // replayed so every peer, including those holding only a placeholder
        // that is never opened for the cast, agrees the cast is legal and on
        // disguise's ward; placeholder holders check it once the card opens.
        if let UiCommand::PriorityAction {
            action_ref: Some(action_ref),
            ..
        } = &command
            && let Some((spell, kind)) = face_down_cast_claim_for_action_ref(action_ref)
            && self
                .game
                .object(spell)
                .is_some_and(|object| !matches!(object.zone, Zone::Battlefield | Zone::Stack))
        {
            self.game.set_hidden_face_down_cast_claim(spell, kind);
        }
        self.clear_active_resolving_stack_object();
        self.last_crypto_requirements.clear();
        self.pending_crypto_audit_before = Some(self.capture_crypto_audit_state());
        // An opening entry can ask about objects in its suspended game.
        if self
            .pregame
            .as_ref()
            .is_none_or(|p| p.pending_opening_entry.is_none())
        {
            self.pending_decision_game = None;
        }

        let pending_ctx = self
            .pending_decision
            .take()
            .ok_or_else(|| JsValue::from_str("no pending decision to dispatch"))?;
        if matches!(pending_ctx, DecisionContext::Priority(_)) {
            self.active_viewed_cards = None;
            self.pending_decision_game = None;
            self.active_audit_viewed_cards.clear();
        }
        let mut dispatch_perf = DispatchPerfMetrics {
            command_kind: ui_command_kind(&command).to_string(),
            pending_decision_kind: decision_context_kind(&pending_ctx).to_string(),
            command_decode_ms,
            ..DispatchPerfMetrics::default()
        };

        // A manual entry can suspend setup with its own replacement/as-enters
        // decision. Finish that replay before returning to pregame decisions.
        if self.pregame.is_some() && self.pending_replay_action.is_none() {
            return self.dispatch_pregame_decision(pending_ctx, command);
        }

        let private_cost_reservation = match self.private_cost_reservation_for_command(&pending_ctx, &command) {
            Ok(reservation)=>reservation,
            Err(error)=>{self.pending_decision=Some(pending_ctx);return Err(error);}
        };
        let is_private_cost_action = private_cost_reservation.is_some();
        if is_private_cost_action { self.runner_pending_decision=false; }
        // If this decision came from the TurnRunner, route through runner.respond_*()
        if self.runner_pending_decision && !is_private_cost_action {
            self.runner_pending_decision = false;
            return self.dispatch_runner_decision(pending_ctx, command);
        }

        if self.pending_live_continuation.is_some() && !is_private_cost_action {
            return self.dispatch_live_priority_continuation(pending_ctx, command);
        }

        if self.pending_replay_action.is_none() && !is_private_cost_action
            && self.decision_uses_live_priority_response(&pending_ctx)
        {
            return self.dispatch_live_priority_response(pending_ctx, command);
        }

        if let Some(mut replay) = self.pending_replay_action.take() {
            if replay_can_apply_legend_rule_choice_live(&replay.root, &pending_ctx) {
                let DecisionContext::SelectObjects(ref objects) = pending_ctx else {
                    unreachable!("legend-rule replay prompt should be select_objects");
                };
                let UiCommand::SelectObjects {
                    object_ids,
                    object_stable_ids,
                    object_hidden_refs,
                } = command.clone()
                else {
                    self.pending_decision = Some(pending_ctx);
                    self.pending_replay_action = Some(replay);
                    return Err(JsValue::from_str(
                        "unexpected command for legend rule decision",
                    ));
                };
                let object_ids = match normalize_select_object_choice_ids(
                    &self.game,
                    objects,
                    &object_ids,
                    &object_stable_ids,
                    &object_hidden_refs,
                ) {
                    Ok(ids) => ids,
                    Err(err) => {
                        self.pending_decision = Some(pending_ctx);
                        self.pending_replay_action = Some(replay);
                        return Err(err);
                    }
                };
                let legal_ids: Vec<u64> = objects
                    .candidates
                    .iter()
                    .filter(|obj| obj.legal)
                    .map(|obj| obj.id.0)
                    .collect();
                if let Err(err) = validate_object_selection(
                    objects.min,
                    objects.max,
                    objects.allow_partial_completion,
                    &object_ids,
                    &legal_ids,
                ) {
                    self.pending_decision = Some(pending_ctx);
                    self.pending_replay_action = Some(replay);
                    return Err(err);
                }
                let Some(keep_id) = object_ids.first().copied().map(ObjectId::from_raw) else {
                    self.pending_decision = Some(pending_ctx);
                    self.pending_replay_action = Some(replay);
                    return Err(JsValue::from_str("legend rule requires one chosen object"));
                };
                let legend_group = legal_ids
                    .iter()
                    .copied()
                    .map(ObjectId::from_raw)
                    .collect::<Vec<_>>();
                // CR 616.1 / 704.5j: the removed legends' controller chooses
                // among their zone-change replacement effects. Apply the
                // choice live with the replayable decision maker; if a
                // replacement choice is needed, undo the probe and take the
                // general replay path below so the player is prompted.
                let legend_pending_context = match self.probe_legend_rule_choice_live(keep_id, &legend_group) {
                    Ok(pending) => pending,
                    Err(error) => {
                        self.pending_decision = Some(pending_ctx);
                        self.pending_replay_action = Some(replay);
                        return Err(JsValue::from_str(&error));
                    }
                };
                if legend_pending_context.is_some() {
                    // The probe restores the original live state before replay.
                } else {
                    if let Err(error) = ironsmith::game_loop::try_drain_pending_trigger_events(
                        &mut self.game, &mut self.trigger_queue,
                    ) {
                        self.restore_replay_checkpoint(&replay.checkpoint);
                        self.pending_decision = Some(pending_ctx);
                        self.pending_replay_action = Some(replay);
                        return Err(JsValue::from_str(&error.to_string()));
                    }
                    self.pending_action_checkpoint = None;
                    self.pending_replay_action = None;
                    self.pending_decision = None;
                    self.clear_active_resolving_stack_object();
                    if let Err(err) = self.advance_until_decision() {
                        self.restore_replay_checkpoint(&replay.checkpoint);
                        self.pending_decision = Some(pending_ctx);
                        self.pending_replay_action = Some(replay);
                        return Err(err);
                    }
                    return self.snapshot();
                }
            }
            let answer = match self.command_to_replay_answer(&pending_ctx, command.clone()) {
                Ok(answer) => answer,
                Err(err) => {
                    self.pending_decision = Some(pending_ctx);
                    self.pending_replay_action = Some(replay);
                    return Err(err);
                }
            };
            replay.nested_answers.push(answer);
            let should_track_action_checkpoint = self.pending_action_checkpoint.is_none()
                && Self::replay_answers_start_cancelable_action_chain(
                    &replay.root,
                    &replay.nested_answers,
                );
            let live_checkpoint = self.capture_replay_checkpoint();
            let progress = if matches!(&replay.root, ReplayRoot::PrivateHandSpecialAction(_)) || self.decision_requires_root_reexecution(&pending_ctx) {
                match self.execute_with_replay(
                    &replay.checkpoint,
                    &replay.root,
                    &replay.nested_answers,
                ) {
                    Ok(ReplayOutcome::NeedsDecision(next_ctx)) => {
                        if should_track_action_checkpoint {
                            self.pending_action_checkpoint = Some(replay.checkpoint.clone());
                        }
                        self.pending_decision = Some(next_ctx);
                        self.pending_replay_action = Some(replay);
                        return self.snapshot();
                    }
                    Ok(ReplayOutcome::Complete(progress)) => progress,
                    Err(err) => {
                        self.restore_replay_checkpoint(&live_checkpoint);
                        self.pending_decision = Some(pending_ctx);
                        self.pending_replay_action = Some(replay);
                        return Err(err);
                    }
                }
            } else {
                let response = match self.command_to_response(&pending_ctx, command) {
                    Ok(response) => response,
                    Err(err) => {
                        self.pending_decision = Some(pending_ctx);
                        self.pending_replay_action = Some(replay);
                        return Err(err);
                    }
                };
                let carry_viewed_cards = self.active_viewed_cards.clone();
                let mut live_dm = WasmReplayDecisionMaker::new(&[]);
                let result = apply_priority_response_with_dm(
                    &mut self.game,
                    &mut self.trigger_queue,
                    &mut self.priority_state,
                    &response,
                    &mut live_dm,
                );
                self.prompt_follows_action = live_dm.prompt_follows_action;
                let (pending_context, viewed_cards, audit_viewed_cards, pending_game) = live_dm.finish();
                self.pending_decision_game = pending_game;
                self.active_viewed_cards =
                    merge_carried_active_viewed_cards(carry_viewed_cards, viewed_cards);
                self.active_audit_viewed_cards = audit_viewed_cards;

                if let Some(next_ctx) = pending_context {
                    self.sync_active_resolving_stack_object_for_prompt(Some(&live_checkpoint));
                    if should_track_action_checkpoint {
                        self.pending_action_checkpoint = Some(replay.checkpoint.clone());
                    }
                    if self.decision_requires_root_reexecution(&next_ctx) {
                        self.priority_state.pending_continuation = None;
                        self.pending_live_continuation = Some(LivePriorityContinuation {
                            checkpoint: live_checkpoint,
                            root: PendingPriorityContinuation::ApplyResponse(response),
                            answers: Vec::new(),
                            speculative_progress: match (&next_ctx, &result) {
                                (DecisionContext::Boolean(_), Ok(progress)) => {
                                    Some(progress.clone())
                                }
                                _ => None,
                            },
                        });
                        self.pending_decision = Some(next_ctx);
                        self.pending_replay_action = None;
                        return self.snapshot();
                    }
                    self.pending_decision = Some(next_ctx);
                    self.pending_replay_action = Some(replay);
                    return self.snapshot();
                }

                match result {
                    Ok(progress) => progress,
                    Err(err) => {
                        self.restore_replay_checkpoint(&live_checkpoint);
                        self.pending_decision = Some(pending_ctx);
                        self.pending_replay_action = Some(replay);
                        return Err(JsValue::from_str(&format!("dispatch failed: {err}")));
                    }
                }
            };

            match progress {
                GameProgress::NeedsDecisionCtx(next_ctx) => {
                    self.sync_active_resolving_stack_object_for_prompt(Some(&live_checkpoint));
                    if self.priority_action_chain_still_pending() {
                        if should_track_action_checkpoint {
                            self.pending_action_checkpoint = Some(replay.checkpoint.clone());
                        }
                        self.pending_decision = Some(next_ctx);
                        self.pending_replay_action = Some(replay);
                        return self.snapshot();
                    }

                    self.finish_payment_disclosure();
                    // The spell/ability is now committed. Follow-up prompts
                    // produced during resolution must not preserve Undo for
                    // the action that just finished paying its costs.
                    self.pending_action_checkpoint = None;
                    self.pending_decision = Some(next_ctx);
                    self.pending_replay_action = Some(replay);
                    self.snapshot()
                }
                progress => {
                    self.clear_active_resolving_stack_object();
                    self.finish_payment_disclosure();
                    if Self::replay_root_starts_undoable_action(&replay.root) {
                        self.priority_epoch_has_undoable_action = true;
                    }
                    if self.replay_chain_has_irreversible_mana_activation(&replay)
                        || self.replay_root_mana_activation_added_to_stack(
                            &replay.checkpoint,
                            &replay.root,
                        )
                    {
                        self.priority_epoch_undo_locked_by_mana = true;
                        self.irreversible_mana_lock_generation += 1;
                    }
                    self.priority_epoch_undo_land_stable_id =
                        self.committed_undo_land_stable_id(&replay.checkpoint, &replay.root);
                    self.pending_action_checkpoint = None;
                    self.pending_replay_action = None;
                    self.apply_progress(progress)?;
                    self.snapshot()
                }
            }
        } else {
            dispatch_perf.route_kind = "fresh_response".to_string();
            let command_to_response_started_at = PerfTimer::start();
            let response = match if is_private_cost_action {
                Ok(PriorityResponse::PriorityAction(LegalAction::PassPriority))
            } else { self.command_to_response(&pending_ctx, command) } {
                Ok(response) => response,
                Err(err) => {
                    self.pending_decision = Some(pending_ctx);
                    dispatch_perf.outcome_kind = "command_to_response_error".to_string();
                    self.store_dispatch_perf(dispatch_started_at, dispatch_perf);
                    return Err(err);
                }
            };
            dispatch_perf.command_to_response_ms = command_to_response_started_at.elapsed_ms();

            let checkpoint_started_at = PerfTimer::start();
            let checkpoint = self.capture_replay_checkpoint();
            dispatch_perf.checkpoint_capture_ms = checkpoint_started_at.elapsed_ms();
            let should_track_action_checkpoint = self.pending_action_checkpoint.is_none()
                && (is_private_cost_action || Self::response_starts_cancelable_action_chain(&response));
            let root = private_cost_reservation.map(ReplayRoot::PrivateHandSpecialAction)
                .unwrap_or(ReplayRoot::Response(response));
            let execute_started_at = PerfTimer::start();
            let outcome = match self.execute_with_replay(&checkpoint, &root, &[]) {
                Ok(outcome) => outcome,
                Err(err) => {
                    self.pending_decision = Some(pending_ctx);
                    self.pending_replay_action = None;
                    dispatch_perf.execute_with_replay_ms = execute_started_at.elapsed_ms();
                    dispatch_perf.replay_execution = self.last_replay_execution_perf.clone();
                    dispatch_perf.outcome_kind = "execute_with_replay_error".to_string();
                    self.store_dispatch_perf(dispatch_started_at, dispatch_perf);
                    return Err(err);
                }
            };
            dispatch_perf.execute_with_replay_ms = execute_started_at.elapsed_ms();
            dispatch_perf.replay_execution = self.last_replay_execution_perf.clone();
            match outcome {
                ReplayOutcome::NeedsDecision(next_ctx) => {
                    self.sync_active_resolving_stack_object_for_prompt(Some(&checkpoint));
                    if should_track_action_checkpoint {
                        self.pending_action_checkpoint = Some(checkpoint.clone());
                    }
                    self.pending_decision = Some(next_ctx);
                    self.pending_replay_action = Some(PendingReplayAction {
                        checkpoint,
                        root,
                        nested_answers: Vec::new(),
                    });
                    dispatch_perf.outcome_kind = "needs_decision".to_string();
                    self.finish_dispatch_with_snapshot(dispatch_started_at, dispatch_perf)
                }
                ReplayOutcome::Complete(progress) => {
                    match progress {
                        GameProgress::NeedsDecisionCtx(next_ctx) => {
                            self.sync_active_resolving_stack_object_for_prompt(Some(&checkpoint));
                            if self.priority_action_chain_still_pending() {
                                if should_track_action_checkpoint {
                                    self.pending_action_checkpoint = Some(checkpoint.clone());
                                }
                                self.pending_decision = Some(next_ctx);
                                self.pending_replay_action = Some(PendingReplayAction {
                                    checkpoint,
                                    root,
                                    nested_answers: Vec::new(),
                                });
                                dispatch_perf.outcome_kind =
                                    "complete_pending_needs_decision".to_string();
                                return self.finish_dispatch_with_snapshot(
                                    dispatch_started_at,
                                    dispatch_perf,
                                );
                            }

                            self.finish_payment_disclosure();
                            // The spell/ability is now committed. Follow-up prompts
                            // produced during resolution must not preserve Undo for
                            // the action that just finished paying its costs.
                            self.pending_action_checkpoint = None;
                            self.pending_decision = Some(next_ctx);
                            self.pending_replay_action = Some(PendingReplayAction {
                                checkpoint,
                                root,
                                nested_answers: Vec::new(),
                            });
                            dispatch_perf.outcome_kind = "complete_resolution_prompt".to_string();
                            self.finish_dispatch_with_snapshot(dispatch_started_at, dispatch_perf)
                        }
                        progress => {
                            self.clear_active_resolving_stack_object();
                            self.finish_payment_disclosure();
                            if Self::replay_root_starts_undoable_action(&root) {
                                self.priority_epoch_has_undoable_action = true;
                            }
                            if Self::replay_root_has_irreversible_mana_activation(
                                &checkpoint.game,
                                &root,
                            ) || self
                                .replay_root_mana_activation_added_to_stack(&checkpoint, &root)
                            {
                                self.priority_epoch_undo_locked_by_mana = true;
                                self.irreversible_mana_lock_generation += 1;
                            }
                            self.priority_epoch_undo_land_stable_id =
                                self.committed_undo_land_stable_id(&checkpoint, &root);
                            self.pending_action_checkpoint = None;
                            self.pending_replay_action = None;
                            let apply_progress_started_at = PerfTimer::start();
                            self.apply_progress(progress)?;
                            dispatch_perf.apply_progress_ms =
                                apply_progress_started_at.elapsed_ms();
                            dispatch_perf.advance_until_decision =
                                self.last_advance_until_decision_perf.clone();
                            dispatch_perf.outcome_kind = "complete_progress".to_string();
                            self.finish_dispatch_with_snapshot(dispatch_started_at, dispatch_perf)
                        }
                    }
                }
            }
        }
    }
}

/// Whether a card can trigger from its owner's hand as it is drawn (Miracle,
/// CR 702.94a) or can give that ability to other cards (miracle granters such
/// as Lorehold, the Historian).
fn card_definition_has_splice(definition: &CardDefinition) -> bool {
    definition.abilities.iter().any(|ability| {
        matches!(
            &ability.kind,
            ironsmith::ability::AbilityKind::Static(static_ability)
                if static_ability.splice_spec().is_some()
        )
    }) || definition
        .canonical_text
        .to_ascii_lowercase()
        .contains("splice onto")
}

pub(crate) fn card_definition_has_hand_event_reveal_cast(definition: &CardDefinition) -> bool {
    definition
        .alternative_casts
        .iter()
        .any(|method| method.battlefield_instructions().hand_reveal_event.is_some())
}

pub(crate) fn card_definition_may_trigger_when_drawn(definition: &CardDefinition) -> bool {
    definition
        .alternative_casts
        .iter()
        .any(|method| method.uses_first_draw_reveal())
        || definition.abilities.iter().any(|ability| {
            matches!(ability.kind, ironsmith::ability::AbilityKind::Triggered(_))
                && ability.functional_zones.contains(&Zone::Hand)
        })
        || definition.canonical_text.to_ascii_lowercase().contains("miracle")
}


#[cfg(test)]
mod replacement_entry_boundary_tests {
    use super::*;

    fn setup() -> (WasmGame, CardDefinition, PlayerId, ObjectId) {
        let alice = PlayerId::from_index(0);
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
        let definition = CardDefinition::new(
            ironsmith::CardBuilder::new(ironsmith::ids::CardId::new(), "Manual entry fixture")
                .card_types(vec![ironsmith::types::CardType::Creature])
                .power_toughness(ironsmith::card::PowerToughness::fixed(2, 2))
                .build(),
        );
        let source = wasm.game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        wasm.game.take_pending_trigger_events();
        (wasm, definition, alice, source)
    }

    fn install_program(
        wasm: &mut WasmGame,
        source: ObjectId,
        alice: PlayerId,
        effects: Vec<ironsmith::Effect>,
    ) -> ironsmith::replacement::ReplacementEffectId {
        wasm.game.effect_store.replacement_effects.add_one_shot_effect(
            ironsmith::replacement::ReplacementEffect::with_matcher(
                source,
                alice,
                ironsmith::events::zones::matchers::WouldEnterBattlefieldMatcher::creature(),
                ironsmith::replacement::ReplacementAction::AsEntersProgram(
                    ironsmith::resolution::ResolutionProgram::from_effects(effects),
                ),
            ),
        )
    }

    #[test]
    fn manual_copy_entry_chooses_equipment_and_resumes_pregame() {
        let _guard = crate::test_id_counter_guard();
        for pregame in [false, true] {
            for candidate_count in [0, 1, 2] {
                for decline in [false, true] {
                    let (mut wasm, _, alice, _) = setup();
                    let definition = ironsmith_registry_test::compile_to_runtime_definition(
                        "Masterwork of Ingenuity",
                        "Mana cost: {1}\nType: Artifact — Equipment\nYou may have this Equipment enter as a copy of any Equipment on the battlefield.",
                        false,
                    ).unwrap();
                    wasm.registry.register(definition);
                    let equipment = |name: &str| CardDefinition::new(
                        ironsmith::CardBuilder::new(CardId::new(), name)
                            .card_types(vec![CardType::Artifact])
                            .subtypes(vec![ironsmith::types::Subtype::Equipment])
                            .build(),
                    );
                    // Neither non-Equipment permanents nor Equipment in another
                    // zone may become candidates. Opponents' Equipment may.
                    wasm.game.create_object_from_definition(
                        &equipment("Buried Equipment"), alice, Zone::Graveyard,
                    );
                    let candidates: Vec<_> = (0..candidate_count).map(|index| {
                        wasm.game.create_object_from_definition(
                            &equipment(&format!("Equipment {index}")),
                            PlayerId::from_index(index as u8), Zone::Battlefield,
                        )
                    }).collect();
                    if pregame {
                        wasm.pregame = Some(PregameState::new(
                            &[alice, PlayerId::from_index(1)], 7, MatchFormatInput::Normal,
                        ));
                        wasm.advance_until_decision().unwrap();
                    }
                    let before = wasm.game.battlefield.clone();
                    let id = wasm.add_card_to_zone(
                        0, "Masterwork of Ingenuity".into(), "battlefield".into(), false,
                    ).unwrap();
                    if candidate_count > 0 {
                        assert_eq!(id, 0, "entry waits for an explicit choice");
                        assert_eq!(wasm.game.battlefield, before, "entry remains uncommitted");
                        let Some(DecisionContext::SelectOptions(context)) = &wasm.pending_decision else {
                            panic!("expected a copy choice");
                        };
                        assert_eq!(context.description, "Choose what to copy as this permanent enters");
                        assert_eq!(context.options.len(), candidate_count + 1);
                        let option = if decline {
                            context.options.iter().find(|option| option.description == "Don't copy").unwrap()
                        } else {
                            context.options.iter().find(|option| option.object_id == candidates.last().copied()).unwrap()
                        };
                        let command = UiCommand::SelectOptions { option_indices: vec![option.index] };
                        // Exercise real routing/replay without native JS serialization.
                        wasm.previewing_crypto_requirements = true;
                        wasm.dispatch_typed_command(command, 0.0).unwrap();
                        wasm.previewing_crypto_requirements = false;
                    } else {
                        assert_ne!(id, 0);
                    }
                    assert!(wasm.pending_replay_action.is_none());
                    assert_eq!(wasm.game.battlefield.len(), before.len() + 1);
                    let entered = wasm.game.battlefield.iter().find(|id| !before.contains(id)).unwrap();
                    let expected = if decline || candidate_count == 0 {
                        "Masterwork of Ingenuity".to_string()
                    } else {
                        format!("Equipment {}", candidate_count - 1)
                    };
                    assert_eq!(wasm.game.object(*entered).unwrap().name, expected);
                    if pregame {
                        assert!(wasm.pregame.is_some());
                        assert!(matches!(wasm.pending_decision, Some(DecisionContext::Priority(_))));
                    }
                }
            }
        }
    }

    #[derive(Debug, Clone)]
    struct OversizedSnapshotGraph;
    impl ironsmith::static_abilities::StaticAbilityKind for OversizedSnapshotGraph {
        fn id(&self) -> ironsmith::static_abilities::StaticAbilityId {
            ironsmith::static_abilities::StaticAbilityId::Anthem
        }
        fn display(&self) -> String { "Oversized snapshot discovery fixture".into() }
        fn generate_effects(&self, source: ObjectId, controller: PlayerId, _game: &GameState)
            -> Vec<ironsmith::continuous::ContinuousEffect> {
            (0..16_385).map(|_| ironsmith::continuous::ContinuousEffect::new(
                source, controller, ironsmith::continuous::EffectTarget::Source,
                ironsmith::continuous::Modification::ModifyPower(1))).collect()
        }
    }

    #[test]
    fn forced_face_up_executes_the_shared_immediate_program() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let (mut wasm, _, alice, source) = setup();
        wasm.game.object_mut(source).unwrap().abilities_mut().push(
            ironsmith::ability::Ability::static_ability(
                ironsmith::static_abilities::StaticAbility::from_model(
                    ironsmith::static_abilities::CompiledStaticAbility::as_turns_face_up_effect_program(
                        vec![ironsmith::Effect::gain_life(2)].into(), "this creature", None))));
        assert!(wasm.game.set_face_down(source));
        wasm.game.refresh_continuous_state().unwrap();
        wasm.force_turn_face_up(0, source.0).expect("forced reveal must execute successfully");
        assert!(!wasm.game.is_face_down(source));
        assert!(wasm.game.object(source).unwrap().face_down_cast_state.is_none());
        assert_eq!(wasm.game.player(alice).unwrap().life, 22);
    }

    fn install_face_up_program(wasm: &mut WasmGame, source: ObjectId, effects: Vec<ironsmith::Effect>) {
        wasm.game.object_mut(source).unwrap().abilities_mut().push(
            ironsmith::ability::Ability::static_ability(
                ironsmith::static_abilities::StaticAbility::from_model(
                    ironsmith::static_abilities::CompiledStaticAbility::as_turns_face_up_effect_program(
                        effects.into(), "this creature", None))));
    }

    #[test]
    fn forced_face_up_failures_preserve_overlay_program_prefix_and_host_state() {
        let _id_counter_guard = crate::test_id_counter_guard();
        for discovery in [false, true] {
            let (mut wasm, definition, alice, source) = setup();
            install_face_up_program(&mut wasm, source, vec![ironsmith::Effect::gain_life(2),
                ironsmith::Effect::lose_life(ironsmith::effect::Value::X)]);
            assert!(wasm.game.set_face_down(source));
            let producer = if discovery {
                let producer = wasm.game.create_object_from_definition(&definition, alice, Zone::Battlefield);
                wasm.game.object_mut(producer).unwrap().abilities_mut().push(
                    ironsmith::ability::Ability::static_ability(
                        ironsmith::static_abilities::StaticAbility::new(OversizedSnapshotGraph)));
                wasm.game.take_pending_trigger_events();
                Some(producer)
            } else { None };
            let revision = wasm.game.effect_store.continuous_effects.revision();
            let ids = snapshot_id_counters();
            for _ in 0..2 {
                let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
                let error = wasm.force_turn_face_up_with_dm(alice, source, &mut dm).unwrap_err();
                if discovery {
                    assert!(matches!(error, ForceFaceUpError::ContinuousDiscovery(
                        ironsmith::static_ability_processor::StaticEffectDiscoveryError::EffectLimit {
                            maximum: 16_384, completed_rounds: 0 })));
                } else {
                    assert!(matches!(error, ForceFaceUpError::Execution(
                        ironsmith::effects::ExecutionError::UnresolvableValue(_))));
                }
                assert!(wasm.game.is_face_down(source));
                assert!(wasm.game.object(source).unwrap().face_down_cast_state.is_some());
                assert_eq!(wasm.game.player(alice).unwrap().life, 20);
                assert_eq!(wasm.game.effect_store.continuous_effects.revision(), revision);
                let current_ids = snapshot_id_counters();
                assert_eq!((current_ids.player, current_ids.object, current_ids.card),
                    (ids.player, ids.object, ids.card));
                assert!(wasm.game.take_pending_trigger_events().is_empty());
                assert!(wasm.trigger_queue.is_empty());
                assert!(wasm.game.stack.is_empty());
            }
            if let Some(producer) = producer {
                wasm.game.object_mut(producer).unwrap().abilities_mut().clear();
            }
            // Turning face up restores these saved abilities, not the visible overlay.
            let object = wasm.game.object_mut(source).unwrap();
            std::sync::Arc::make_mut(&mut object.face_down_cast_state.as_mut().unwrap().abilities).clear();
            object.abilities_mut().clear();
            let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
            wasm.force_turn_face_up_with_dm(alice, source, &mut dm).unwrap();
            assert!(!wasm.game.is_face_down(source));
            assert!(wasm.game.object(source).unwrap().face_down_cast_state.is_none());
        }
    }

    #[test]
    fn forced_face_up_rejection_emits_no_event_and_allows_retry() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let (mut wasm, definition, alice, source) = setup();
        wasm.game.object_mut(source).unwrap().abilities_mut().push(
            ironsmith::ability::Ability::static_ability(ironsmith::static_abilities::StaticAbility::restriction(
                ironsmith::effect::Restriction::TurnFaceUp(ironsmith::filter::ObjectFilter::source()), "This cannot turn face up".into())));
        assert!(wasm.game.set_face_down(source));
        // The source's own ability is inactive face down; use an independent producer.
        let producer = wasm.game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        wasm.game.object_mut(producer).unwrap().abilities_mut().push(
            ironsmith::ability::Ability::static_ability(ironsmith::static_abilities::StaticAbility::restriction(
                ironsmith::effect::Restriction::TurnFaceUp(ironsmith::filter::ObjectFilter::creature()), "Creatures cannot turn face up".into())));
        wasm.game.take_pending_trigger_events();
        for _ in 0..2 {
            let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
            assert!(matches!(wasm.force_turn_face_up_with_dm(alice, source, &mut dm),
                Err(ForceFaceUpError::NotTurnedFaceUp)));
            assert!(wasm.game.is_face_down(source));
            assert!(wasm.game.object(source).unwrap().face_down_cast_state.is_some());
            assert!(wasm.game.take_pending_trigger_events().is_empty());
            assert!(wasm.trigger_queue.is_empty());
        }
        wasm.game.object_mut(producer).unwrap().abilities_mut().clear();
        wasm.game.object_mut(source).unwrap().abilities_mut().clear();
        let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
        wasm.force_turn_face_up_with_dm(alice, source, &mut dm).unwrap();
        assert!(!wasm.game.is_face_down(source));
    }

    #[test]
    fn forced_face_up_public_prompt_replays_all_programs_once() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let (mut wasm, _, alice, source) = setup();
        install_face_up_program(&mut wasm, source, vec![ironsmith::Effect::gain_life(2),
            ironsmith::Effect::may(vec![ironsmith::Effect::gain_life(1)]),
            ironsmith::Effect::may(vec![ironsmith::Effect::gain_life(3)])]);
        assert!(wasm.game.set_face_down(source));
        wasm.force_turn_face_up(0, source.0).unwrap();
        assert!(wasm.pending_decision.is_some());
        assert!(wasm.game.is_face_down(source));
        assert_eq!(wasm.game.player(alice).unwrap().life, 20);
        let replay = wasm.pending_replay_action.clone().expect("public operation must retain replay");
        assert!(matches!(replay.root, ReplayRoot::ForceTurnFaceUp { player, object }
            if player == alice && object == source));
        let first = wasm.execute_with_replay(&replay.checkpoint, &replay.root,
            &[ReplayDecisionAnswer::Boolean(true)]).unwrap();
        assert!(matches!(first, ReplayOutcome::NeedsDecision(DecisionContext::Boolean(_))));
        assert!(wasm.game.is_face_down(source));
        assert_eq!(wasm.game.player(alice).unwrap().life, 20);
        assert!(wasm.game.take_pending_trigger_events().is_empty());
        let done = wasm.execute_with_replay(&replay.checkpoint, &replay.root,
            &[ReplayDecisionAnswer::Boolean(true), ReplayDecisionAnswer::Boolean(true)]).unwrap();
        assert!(matches!(done, ReplayOutcome::Complete(GameProgress::Continue)));
        assert!(!wasm.game.is_face_down(source));
        assert!(wasm.game.object(source).unwrap().face_down_cast_state.is_none());
        assert_eq!(wasm.game.player(alice).unwrap().life, 26);
        assert!(wasm.game.take_pending_trigger_events().is_empty());
    }

    #[test]
    fn snapshot_refresh_failure_preserves_host_state_and_allows_retry() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let (mut wasm, _, alice, source) = setup();
        wasm.prepare_snapshot_continuous_state().unwrap();
        let shield = wasm.game.effect_store.replacement_effects.add_one_shot_effect(
            ironsmith::replacement::ReplacementEffect::with_matcher(source, alice,
                ironsmith::events::life::matchers::WouldGainLifeMatcher::you(),
                ironsmith::replacement::ReplacementAction::Modify(
                    ironsmith::replacement::EventModification::Add(1))));
        wasm.game.object_mut(source).unwrap().abilities_mut().push(
            ironsmith::ability::Ability::static_ability(ironsmith::static_abilities::StaticAbility::new(
                OversizedSnapshotGraph)));
        let stable = wasm.game.object(source).unwrap().stable_id;
        wasm.game.record_ui_battlefield_transition(
            ironsmith::game_state::UiBattlefieldTransitionKind::Damaged, stable);
        wasm.snapshot_serial = 41;
        let key = wasm.snapshot_cache_key(None, false, None, &None);
        wasm.cached_snapshot = Some(CachedSnapshot {
            key: key.clone(), value: JsValue::NULL, perf: SnapshotPerfMetrics::default(),
        });
        let revision = wasm.game.effect_store.continuous_effects.revision();
        for _ in 0..2 {
            let error = wasm.snapshot_json_for_host().unwrap_err();
            assert!(matches!(error, SnapshotJsonError::ContinuousDiscovery(
                ironsmith::static_ability_processor::StaticEffectDiscoveryError::EffectLimit {
                    maximum: 16_384, completed_rounds: 0 })));
            assert_eq!(wasm.snapshot_serial, 41);
            assert_eq!(wasm.cached_snapshot.as_ref().unwrap().key, key);
            assert!(wasm.game.has_ui_battlefield_transitions());
            assert_eq!(wasm.game.effect_store.continuous_effects.revision(), revision);
            assert!(wasm.game.effect_store.replacement_effects.get_effect(shield).is_some());
            assert!(wasm.game.effect_store.replacement_effects.is_one_shot(shield));
            assert_eq!(wasm.game.player(alice).unwrap().life, 20);
            assert!(wasm.game.stack.is_empty());
            assert!(wasm.game.take_pending_trigger_events().is_empty());
            assert!(wasm.trigger_queue.is_empty());
            assert!(!wasm.game.continuous_state_is_clean_public());
        }
        wasm.game.object_mut(source).unwrap().abilities_mut().clear();
        let rendered = wasm.snapshot_json().expect("corrected graph must render on retry");
        assert!(!rendered.is_empty());
        assert_eq!(wasm.snapshot_serial, 42);
        assert!(wasm.cached_snapshot.is_none());
        assert!(!wasm.game.has_ui_battlefield_transitions());
        assert!(wasm.game.continuous_state_is_clean_public());
        assert!(wasm.game.effect_store.replacement_effects.get_effect(shield).is_some());
    }

    #[test]
    fn manual_entry_error_restores_temporary_object_and_replacement_prefix() {
        let _id_counter_guard = crate::test_id_counter_guard();
        for skip_triggers in [false, true] {
            for fails in [false, true] {
                let (mut wasm, definition, alice, source) = setup();
                let mut effects = vec![ironsmith::Effect::gain_life(2)];
                if fails {
                    effects.push(ironsmith::Effect::lose_life(ironsmith::effect::Value::X));
                }
                let replacement = install_program(&mut wasm, source, alice, effects);
                let command_count = wasm.game.command_zone.len();
                let battlefield_count = wasm.game.battlefield.len();
                let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
                let result = wasm.add_card_to_zone_with_dm(
                    alice, &definition, Zone::Battlefield, skip_triggers, &mut dm,
                );
                assert_eq!(wasm.game.command_zone.len(), command_count);
                assert_eq!(wasm.game.player(alice).unwrap().life, if fails { 20 } else { 22 });
                assert_eq!(wasm.game.battlefield.len(), battlefield_count + usize::from(!fails));
                assert_eq!(wasm.game.effect_store.replacement_effects.get_effect(replacement).is_some(), fails);
                if fails {
                    assert!(result.is_err());
                    assert!(wasm.game.take_pending_trigger_events().is_empty());
                    assert!(wasm.trigger_queue.is_empty());
                } else {
                    let entered = ObjectId::from_raw(result.unwrap());
                    assert_eq!(wasm.game.object(entered).unwrap().zone, Zone::Battlefield);
                }
            }
        }
    }

    #[test]
    fn manual_entry_pause_restores_temporary_object_before_replay() {
        let _id_counter_guard = crate::test_id_counter_guard();
        for skip_triggers in [false, true] {
            let (mut wasm, definition, alice, source) = setup();
            let replacement = install_program(&mut wasm, source, alice, vec![
                ironsmith::Effect::gain_life(2),
                ironsmith::Effect::may(vec![ironsmith::Effect::gain_life(1)]),
            ]);
            let command_count = wasm.game.command_zone.len();
            let battlefield_count = wasm.game.battlefield.len();
            let mut paused = WasmReplayDecisionMaker::new(&[]);
            let result = wasm.add_card_to_zone_with_dm(
                alice, &definition, Zone::Battlefield, skip_triggers, &mut paused,
            );
            assert!(paused.awaiting_choice());
            assert!(result.is_err());
            assert_eq!(wasm.game.player(alice).unwrap().life, 20);
            assert_eq!(wasm.game.command_zone.len(), command_count);
            assert_eq!(wasm.game.battlefield.len(), battlefield_count);
            assert!(wasm.game.effect_store.replacement_effects.get_effect(replacement).is_some());
            assert!(wasm.game.take_pending_trigger_events().is_empty());
            assert!(wasm.trigger_queue.is_empty());
            let mut replay = ironsmith::decision::SelectFirstDecisionMaker;
            let entered = wasm.add_card_to_zone_with_dm(
                alice, &definition, Zone::Battlefield, skip_triggers, &mut replay,
            ).unwrap();
            assert_eq!(wasm.game.object(ObjectId::from_raw(entered)).unwrap().zone, Zone::Battlefield);
            assert_eq!(wasm.game.player(alice).unwrap().life, 23);
            assert_eq!(wasm.game.command_zone.len(), command_count);
            assert_eq!(wasm.game.battlefield.len(), battlefield_count + 1);
            assert!(wasm.game.effect_store.replacement_effects.get_effect(replacement).is_none());
        }
    }
}

#[cfg(test)]
mod narrow_hidden_metadata_tests {
    use super::*;

    #[test]
    fn draw_reveal_eligibility_uses_match_decklists_instead_of_registry_cache() {
        let _guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        let plain = CardDefinition::new(ironsmith::CardBuilder::new(CardId::new(), "Plain fixture")
            .card_types(vec![CardType::Land]).build());
        let mut miracle = CardDefinition::new(ironsmith::CardBuilder::new(CardId::new(), "Miracle fixture")
            .card_types(vec![CardType::Sorcery]).build());
        miracle.alternative_casts = vec![ironsmith::alternative_cast::AlternativeCastingMethod::Miracle {
            cost: ironsmith::mana::ManaCost::new(),
        }];
        wasm.registry.register(plain);
        wasm.registry.register(miracle);
        let manifests: Vec<HiddenDeckManifestInput> = [0, 1].into_iter().map(|owner|
            serde_json::from_value(serde_json::json!({"owner": owner})).unwrap()).collect();
        let lists = vec![vec!["Plain fixture".to_string()], vec!["Plain fixture".to_string()]];
        assert!(wasm.hidden_draw_reveal_players_for_setup(&manifests, Some(&lists), None).is_empty());
        let miracle_lists = vec![vec!["Miracle fixture".to_string()], lists[1].clone()];
        assert_eq!(wasm.hidden_draw_reveal_players_for_setup(&manifests, Some(&miracle_lists), None),
            vec![PlayerId::from_index(0)]);
        assert_eq!(wasm.hidden_draw_reveal_players_for_setup(&manifests, None, None),
            vec![PlayerId::from_index(0), PlayerId::from_index(1)]);
    }

    #[test]
    fn hand_event_reveal_eligibility_reads_match_decklists() {
        let _guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        let plain = CardDefinition::new(ironsmith::CardBuilder::new(CardId::new(), "Plain fixture")
            .card_types(vec![CardType::Land]).build());
        use ironsmith::alternative_cast::AlternativeCastingMethod;
        let mut method = AlternativeCastingMethod::alternative_cost("Hand reveal", Some(
            ironsmith::mana::ManaCost::from_pips(vec![vec![ironsmith::mana::ManaSymbol::Generic(1)]])
        ), vec![]);
        let AlternativeCastingMethod::Composed { instructions, .. } = &mut method else { unreachable!() };
        instructions.hand_reveal_event = Some(Box::new(ironsmith_core::CompilerTrigger::leaves_battlefield(
            ironsmith_core::ObjectFilter::permanent().you_control(),
        )));
        let mut reveal = ironsmith::cards::CardDefinition::new(ironsmith::CardBuilder::new(CardId::new(), "Hand reveal fixture")
            .mana_cost(ironsmith::mana::ManaCost::from_pips(vec![vec![ironsmith::mana::ManaSymbol::Generic(3)]]))
            .card_types(vec![CardType::Instant]).build());
        reveal.alternative_casts.push(method);
        assert!(card_definition_has_hand_event_reveal_cast(&reveal), "fixture must compile an event-linked hand reveal");
        wasm.registry.register(plain);
        wasm.registry.register(reveal);
        let manifests: Vec<HiddenDeckManifestInput> = [0, 1].into_iter().map(|owner|
            serde_json::from_value(serde_json::json!({"owner": owner})).unwrap()).collect();
        let lists = vec![vec!["Plain fixture".to_string()], vec!["Hand reveal fixture".to_string()]];
        assert_eq!(wasm.hidden_hand_event_reveal_players_for_setup(&manifests, Some(&lists), None),
            Some(vec![PlayerId::from_index(1)]));
        let unknown = vec![vec!["No such card".to_string()], lists[0].clone()];
        assert_eq!(wasm.hidden_hand_event_reveal_players_for_setup(&manifests, Some(&unknown), None),
            Some(vec![PlayerId::from_index(0)]));
        assert_eq!(wasm.hidden_hand_event_reveal_players_for_setup(&manifests, None, None), None);
    }

    #[test]
    fn narrow_hidden_metadata_reads_committed_game_without_using_pending_game() {
        let _guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
        let owner = PlayerId::from_index(1);
        let id = wasm.game.create_hidden_card_placeholder(owner, Zone::Hand, 9, "initial-9".into());
        let mut info = wasm.game.hidden_card_info(id).unwrap().clone();
        info.public_slot = Some(4);
        info.public_commitment = Some("public-4".into());
        wasm.game.set_hidden_card_info(id, info);
        let before = wasm.hidden_card_state();
        let object = before["objects"].as_array().unwrap().iter()
            .find(|object| object["id"].as_u64() == Some(id.0)).unwrap();
        let hidden = &object["hiddenCard"];
        let expected = serde_json::json!({
            "objectId": id.0, "incarnation": hidden["incarnation"], "owner": hidden["owner"], "zone": object["zone"],
            "slot": hidden["slot"], "commitment": hidden["commitment"],
            "publicSlot": hidden["publicSlot"],
            "publicCommitment": hidden["publicCommitment"].as_str().unwrap_or_default(),
            "originSlot": hidden["originSlot"],
            "originCommitment": hidden["originCommitment"].as_str().unwrap_or_default(),
        });
        let mut pending = wasm.game.clone();
        let mut other = pending.hidden_card_info(id).unwrap().clone();
        other.public_commitment = Some("uncommitted-other".into());
        pending.set_hidden_card_info(id, other);
        wasm.pending_decision_game = Some(Box::new(pending));
        assert_eq!(serde_json::to_value(wasm.committed_hidden_metadata(id)).unwrap(), expected);
        let matches = wasm.committed_hidden_metadata_at_position(1, 4, "public-4");
        assert_eq!(matches.len(), 1);
        assert_eq!(serde_json::to_value(&matches[0]).unwrap(), expected);
        assert!(wasm.committed_hidden_metadata_at_position(1, 4, "uncommitted-other").is_empty());
        assert_eq!(wasm.hidden_card_state(), before);
    }

    #[test]
    fn hidden_card_state_survives_earthbend_and_reads_committed_zones() {
        use ironsmith::effects::{EffectExecutor, ResolvedTarget};
        use ironsmith::effects::EffectContext as ExecutionContext;
        let _guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
        let owner = PlayerId::from_index(0);
        let hand = wasm.game.create_hidden_card_placeholder(owner, Zone::Hand, 7, "ziffle:root:7".into());
        let library = wasm.game.create_hidden_card_placeholder(owner, Zone::Library, 8, "ziffle:root:8".into());
        let exile = wasm.game.create_hidden_card_placeholder(owner, Zone::Exile, 9, "ziffle:root:9".into());
        let definition = CardDefinition::new(ironsmith::CardBuilder::new(CardId::new(), "Forest")
            .card_types(vec![CardType::Land]).build());
        wasm.registry.register(definition.clone());
        let land = wasm.game.create_object_from_definition(&definition, owner, Zone::Battlefield);
        let before = wasm.hidden_card_state();
        let effect = ironsmith::effects::EarthbendEffect::new(
            ironsmith::target::ChooseSpec::target(ironsmith::target::ChooseSpec::Object(
                ironsmith::target::ObjectFilter::land())), 2);
        let mut ctx = ExecutionContext::new_default(land, owner)
            .with_targets(vec![ResolvedTarget::Object(land)]);
        effect.execute(&mut wasm.game, &mut ctx).unwrap();
        assert!(wasm.game.current_has_static_ability_id(land, ironsmith::static_abilities::StaticAbilityId::Haste));
        assert_eq!(wasm.game.calculated_power(land), Some(2));
        assert_eq!(wasm.hidden_card_state(), before,
            "executable effects must not affect the identity/zone query");
        let mut pending = wasm.game.clone();
        pending.move_object_by_game_rule(hand, Zone::Graveyard).unwrap();
        wasm.pending_decision_game = Some(Box::new(pending));
        let state = wasm.hidden_card_state();
        assert_eq!(state["players"][0]["hand"], serde_json::json!([hand.0]));
        assert_eq!(state["exile"], serde_json::json!([exile.0]));
        let object = state["objects"].as_array().unwrap().iter().find(|entry| entry["id"] == library.0).unwrap();
        assert_eq!(object["hiddenCard"]["commitment"], "ziffle:root:8");
        assert!(state.get("registeredContinuous").is_none());
    }

    #[test]
    fn narrow_hidden_metadata_preserves_duplicates_and_reads_current_identity() {
        let _guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
        let owner = PlayerId::from_index(0);
        let first = wasm.game.create_hidden_card_placeholder(owner, Zone::Hand, 7, "same".into());
        let second = wasm.game.create_hidden_card_placeholder(owner, Zone::Library, 7, "same".into());
        let mut info = wasm.game.hidden_card_info(second).unwrap().clone();
        info.public_commitment = Some(String::new());
        wasm.game.set_hidden_card_info(second, info);
        assert_eq!(wasm.committed_hidden_metadata_at_position(0, 7, "same").len(), 2);
        assert!(wasm.committed_hidden_metadata_at_position(1, 7, "same").is_empty());
        assert!(wasm.committed_hidden_metadata_at_position(0, 8, "same").is_empty());
        assert!(wasm.committed_hidden_metadata_at_position(0, 7, "other").is_empty());
        let moved = wasm.game.move_object_by_game_rule(first, Zone::Graveyard).unwrap();
        assert!(wasm.committed_hidden_metadata(first).is_none());
        assert_eq!(wasm.committed_hidden_metadata(moved).unwrap().zone, "graveyard");
        assert_eq!(wasm.committed_hidden_metadata(second).unwrap().public_slot, None);
        // Proposed/resolving spells retain identity while absent from game.stack.
        let stack_id = wasm.game.move_object_by_game_rule(moved, Zone::Stack).unwrap();
        assert!(wasm.game.stack.is_empty());
        assert!(wasm.committed_hidden_metadata(moved).is_none());
        assert_eq!(wasm.committed_hidden_metadata(stack_id).unwrap().zone, "stack");
        // An object in the map but outside the exported checkpoint must stay absent.
        wasm.game.player_mut(owner).unwrap().library.retain(|id| *id != second);
        assert!(wasm.game.object(second).is_some());
        assert!(wasm.committed_hidden_metadata(second).is_none());
        assert_eq!(wasm.committed_hidden_metadata_at_position(0, 7, "same").len(), 1);
    }
}

#[cfg(test)]
mod crypto_preview_output_tests {
    use super::*;

    fn fixture() -> WasmGame {
        let mut wasm = WasmGame::new_with_registry(CardRegistry::new());
        wasm.initialize_empty_match(vec!["A".into(), "B".into()], 20, 1);
        wasm.game.turn.priority_player = Some(PlayerId(0));
        wasm.pending_decision = Some(DecisionContext::Priority(
            ironsmith::decisions::context::PriorityContext::new(
                &wasm.game, PlayerId(0), vec![LegalAction::PassPriority],
            ).unwrap(),
        ));
        wasm
    }

    fn pass() -> UiCommand {
        UiCommand::PriorityAction {
            action_index: None,
            action_ref: Some(PriorityActionRef::PassPriority),
        }
    }

    #[test]
    fn crypto_preview_restores_live_state_and_does_not_render() {
        let _ids = crate::test_id_counter_guard();
        let mut wasm = fixture();
        if let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_mut() {
            ctx.analysis_complete = false;
        }
        assert!(wasm.begin_priority_analysis("live-preview-job".into()));
        let job = &**wasm.priority_analysis_job.as_ref().unwrap() as *const _;
        let before = wasm.build_public_audit_checkpoint();
        let decision = hash_debug_value(&wasm.pending_decision);
        let serial = wasm.snapshot_serial;
        let views = &*wasm.snapshot_object_view_cache as *const _;
        for _ in 0..2 {
            assert!(wasm.preview_typed_crypto_requirements(pass()).unwrap().is_empty());
            assert_eq!(serde_json::to_value(wasm.build_public_audit_checkpoint()).unwrap(), serde_json::to_value(&before).unwrap());
            assert_eq!(hash_debug_value(&wasm.pending_decision), decision);
            assert_eq!(wasm.snapshot_serial, serial);
            assert_eq!(&*wasm.snapshot_object_view_cache as *const _, views);
            assert!(!wasm.previewing_crypto_requirements);
            assert_eq!(&**wasm.priority_analysis_job.as_ref().unwrap() as *const _, job);
        }
        // Observe the speculative output boundary directly, before rollback:
        // a pass executes, but no display snapshot is constructed.
        wasm.previewing_crypto_requirements = true;
        wasm.dispatch_typed_command(pass(), 0.0).unwrap();
        assert_eq!(wasm.snapshot_serial, serial);
        assert!(wasm.pending_crypto_audit_before.is_none());
        wasm.previewing_crypto_requirements = false;
        wasm.snapshot().unwrap();
        assert!(wasm.snapshot_serial > serial);
    }

    #[test]
    fn crypto_preview_error_restores_output_policy_and_live_caches() {
        let _ids = crate::test_id_counter_guard();
        let mut wasm = fixture();
        wasm.pending_decision = None;
        let views = &*wasm.snapshot_object_view_cache as *const _;
        let before = hash_debug_value(&wasm.game);
        assert!(wasm.preview_typed_crypto_requirements(pass()).is_err());
        assert!(!wasm.previewing_crypto_requirements);
        assert!(wasm.pending_decision.is_none());
        assert_eq!(hash_debug_value(&wasm.game), before);
        assert_eq!(&*wasm.snapshot_object_view_cache as *const _, views);
        let serial = wasm.snapshot_serial;
        wasm.snapshot().unwrap();
        assert!(wasm.snapshot_serial > serial);
    }

    #[test]
    fn crypto_preview_output_retains_hidden_move_requirements() {
        let _ids = crate::test_id_counter_guard();
        let mut wasm = fixture();
        let hidden = wasm.game.create_hidden_card_placeholder(PlayerId(0), Zone::Library, 0, "preview-card".into());
        let before = wasm.capture_crypto_audit_state();
        wasm.game.move_object_by_effect(hidden, Zone::Hand).unwrap();
        wasm.pending_crypto_audit_before = Some(before.clone());
        wasm.previewing_crypto_requirements = true;
        wasm.snapshot().unwrap();
        let preview = serde_json::to_value(&wasm.last_crypto_requirements).unwrap();
        assert!(!wasm.last_crypto_requirements.is_empty());
        assert_eq!(wasm.snapshot_serial, 0);
        wasm.previewing_crypto_requirements = false;
        wasm.pending_crypto_audit_before = Some(before);
        wasm.snapshot().unwrap();
        assert_eq!(serde_json::to_value(&wasm.last_crypto_requirements).unwrap(), preview);
    }
}
