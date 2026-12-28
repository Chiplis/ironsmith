// A local transaction retains live continuations, unlike a wire checkpoint.
// Registries remain shared; reusable analysis follows its owning branch.
#[derive(Default)]
struct RuntimeBranchAnalysis {
    // Revision keys only identify a state within one branch. Move this memo
    // with its game so equal revisions on diverged branches cannot alias.
    mana_inventory: Option<(u64, Vec<ManaActivationOptionView>)>,
    priority: Option<Box<PriorityAnalysisJob>>,
    payment: Option<Box<PaymentAnalysisJob>>,
    inspector: Option<Box<InspectorAnalysisJob>>,
    last_slice_nodes: usize,
    object_views: Box<SnapshotObjectViewCache>,
    #[cfg(target_arch = "wasm32")]
    js_encoding: SnapshotJsEncodingCache,
}

macro_rules! runtime_savepoint {
    ($($field:ident: $kind:ty),* $(,)?) => {
        pub(super) struct RuntimeSavepoint {
            $($field: $kind,)*
            id_counters: ironsmith::ids::IdCountersSnapshot,
            analysis: RuntimeBranchAnalysis,
        }
        impl Clone for RuntimeSavepoint {
            fn clone(&self) -> Self {
                Self { $($field: self.$field.clone(),)* id_counters: self.id_counters,
                    analysis: RuntimeBranchAnalysis {
                        mana_inventory: self.analysis.mana_inventory.clone(),
                        ..Default::default()
                    } }
            }
        }
        impl RuntimeSavepoint {
            fn capture(game: &WasmGame) -> Self {
                Self { $($field: game.$field.clone(),)* id_counters: snapshot_id_counters(),
                    analysis: RuntimeBranchAnalysis {
                        mana_inventory: game.mana_activation_inventory_cache.borrow().clone(),
                        ..Default::default()
                    } }
            }
            fn restore(self, game: &mut WasmGame) {
                $(game.$field = self.$field;)*
                // Source registration is shared session state, not part of a
                // game transaction. Never reuse a definition ID allocated while
                // preparing a command; only gameplay IDs rewind exactly.
                let mut ids = self.id_counters;
                ids.card = ids.card.max(snapshot_id_counters().card);
                restore_id_counters(ids);
                *game.mana_activation_inventory_cache.get_mut() = self.analysis.mana_inventory;
                game.priority_analysis_job = None;
                game.payment_analysis_job = None;
                game.inspector_analysis_job = None;
                game.snapshot_object_view_cache = Box::default();
                #[cfg(target_arch = "wasm32")]
                { game.snapshot_js_encoding_cache = SnapshotJsEncodingCache::default(); }
            }
            fn exchange(&mut self, game: &mut WasmGame) {
                $(std::mem::swap(&mut self.$field, &mut game.$field);)*
                std::mem::swap(&mut self.analysis.mana_inventory, game.mana_activation_inventory_cache.get_mut());
                let current = snapshot_id_counters();
                let mut incoming = self.id_counters;
                incoming.card = incoming.card.max(current.card);
                restore_id_counters(incoming);
                self.id_counters = current;
                std::mem::swap(&mut self.analysis.priority, &mut game.priority_analysis_job);
                std::mem::swap(&mut self.analysis.payment, &mut game.payment_analysis_job);
                std::mem::swap(&mut self.analysis.inspector, &mut game.inspector_analysis_job);
                std::mem::swap(&mut self.analysis.last_slice_nodes, &mut game.last_analysis_slice_nodes);
                std::mem::swap(&mut self.analysis.object_views, &mut game.snapshot_object_view_cache);
                #[cfg(target_arch = "wasm32")]
                { std::mem::swap(&mut self.analysis.js_encoding, &mut game.snapshot_js_encoding_cache); }
            }
        }
    };
}
runtime_savepoint! {
    priority_grants: SharedPriorityGrants,
    pass_intents: std::collections::BTreeMap<u8, PassIntent>,
    revealed_sticker_sheets: Vec<(PlayerId, Vec<String>)>,
    loop_shortcut: Option<LoopShortcut>,
    game: GameState,
    priority_affordability_cache: HashMap<PlayerId, Vec<LegalAction>>,
    priority_affordability_seed_key: Option<SnapshotCacheKey>,
    priority_affordability_completed_key: Option<SnapshotCacheKey>,
    trigger_queue: TriggerQueue,
    priority_state: PriorityLoopState,
    pregame: Option<PregameState>,
    match_format: MatchFormatInput,
    pending_decision: Option<DecisionContext>,
    pending_decision_game: Option<Box<GameState>>,
    pending_replay_action: Option<PendingReplayAction>,
    pending_action_checkpoint: Option<ReplayCheckpoint>,
    pending_live_action_root: Option<PriorityResponse>,
    action_draft: ActionDraftMode,
    prompt_follows_action: bool,
    payment_disclosure: Option<PaymentDisclosureCommitment>,
    payment_disclosure_generation: u64,
    pending_live_continuation: Option<LivePriorityContinuation>,
    game_over: Option<GameResult>,
    perspective: PlayerId,
    runner: Option<ironsmith::turn_runner::TurnRunner>,
    grand_melee_host_lanes: HashMap<u32, GrandMeleeHostLane>,
    suspended_subgame_hosts: Vec<(Option<ironsmith::turn_runner::TurnRunner>, bool, TriggerQueue, PriorityLoopState, HashMap<u32, GrandMeleeHostLane>)>,
    pending_puzzle_start: bool,
    runner_awaiting_priority: bool,
    runner_pending_decision: bool,
    auto_cleanup_discard: bool,
    priority_epoch_checkpoint: Option<ReplayCheckpoint>,
    priority_epoch_has_undoable_action: bool,
    priority_epoch_undo_locked_by_mana: bool,
    priority_epoch_undo_locked_by_disclosure: bool,
    priority_epoch_undo_land_stable_id: Option<u64>,
    semantic_threshold: f32,
    snapshot_serial: u64,
    active_viewed_cards: Option<ActiveViewedCards>,
    active_audit_viewed_cards: Vec<ActiveViewedCards>,
    last_crypto_requirements: Vec<CryptoRequirementView>,
    pending_crypto_audit_before: Option<CryptoAuditState>,
    active_resolving_stack_object: Option<StackObjectSnapshot>,
    loaded_decks: Vec<Vec<String>>,
    last_snapshot_perf: Option<SnapshotPerfMetrics>,
    last_replay_execution_perf: Option<ReplayExecutionPerfMetrics>,
    last_advance_until_decision_perf: Option<AdvanceUntilDecisionPerfMetrics>,
    dispatch_advance_until_decision_perfs: Vec<AdvanceUntilDecisionPerfMetrics>,
    last_dispatch_perf: Option<DispatchPerfMetrics>,
    manabrew_game_id: String,
    manabrew_human_players: Vec<bool>,
    manabrew_next_prompt_id: u32,
    manabrew_open_prompt: Option<ManabrewOpenPrompt>,
    manabrew_holds: std::collections::BTreeMap<u8, ManabrewHold>,
    cached_snapshot: Option<CachedSnapshot>,
}

// Only allocator metadata crosses to a fresh local analysis worker. This is
// not gameplay state and cannot reconstruct or replace an active runtime.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RuntimeIdentityOrigin {
    player: u8,
    object: u64,
    card: u32,
    stack_ability: u64,
}

#[wasm_bindgen]
impl WasmGame {
    #[wasm_bindgen(js_name = getRuntimeIdentityOrigin)]
    pub fn get_runtime_identity_origin(&self) -> Result<JsValue, JsValue> {
        let ids = snapshot_id_counters();
        RuntimeIdentityOrigin {
            player: ids.player,
            object: self.game.next_object_id_counter(),
            card: ids.card,
            stack_ability: self.game.next_stack_ability_id_counter(),
        }.serialize(&serde_wasm_bindgen::Serializer::json_compatible())
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    #[wasm_bindgen(js_name = initializeRuntimeIdentityOrigin)]
    pub fn initialize_runtime_identity_origin(&mut self, origin: JsValue) -> Result<(), JsValue> {
        if !self.runtime_identity_origin_available || self.snapshot_serial != 0 || !self.game.objects_in_deterministic_order().is_empty()
            || !self.runtime_savepoints.is_empty() || self.runner.is_some()
            || self.pregame.is_some() || self.pending_decision.is_some() {
            return Err(JsValue::from_str("Identity origin requires a fresh runtime"));
        }
        if !origin.is_object() || origin.is_null() {
            return Err(JsValue::from_str("Invalid runtime identity origin"));
        }
        // serde-wasm-bindgen's struct reader visits declared fields only, so
        // deny_unknown_fields alone does not reject extra JS properties.
        for key in js_sys::Object::keys(&js_sys::Object::from(origin.clone())).iter() {
            if !matches!(key.as_string().as_deref(), Some("player" | "object" | "card" | "stackAbility")) {
                return Err(JsValue::from_str("Runtime identity origin contains an unknown field"));
            }
        }
        let origin: RuntimeIdentityOrigin = serde_wasm_bindgen::from_value(origin)
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        if origin.object == 0 || origin.object >= (1_u64 << 53)
            || origin.stack_ability >= (1_u64 << 53) || origin.card == 0 {
            return Err(JsValue::from_str("Invalid runtime identity origin"));
        }
        restore_id_counters(ironsmith::ids::IdCountersSnapshot {
            player: origin.player,
            object: origin.object,
            card: origin.card.max(snapshot_id_counters().card),
        });
        self.runtime_identity_origin_available = false;
        self.game.set_next_object_id_counter(origin.object);
        self.game.set_next_stack_ability_id_counter(origin.stack_ability);
        Ok(())
    }

    /// Copy a retained branch into the visible runtime, preserving the branch.
    #[wasm_bindgen(js_name = copyRuntimeSavepoint)]
    pub fn copy_runtime_savepoint(&mut self, handle: u32) -> Result<JsValue, JsValue> {
        let point = self.runtime_savepoints.get(&handle)
            .ok_or_else(|| JsValue::from_str("runtime branch has expired"))?.clone();
        point.restore(self);
        self.snapshot()
    }

    /// Switch between two lossless runtime branches without copying the game.
    /// The handle retains the previously active branch and remains reusable.
    #[wasm_bindgen(js_name = exchangeRuntimeSavepoint)]
    pub fn exchange_runtime_savepoint(&mut self, handle: u32) -> Result<(), JsValue> {
        let mut point = self.runtime_savepoints.remove(&handle)
            .ok_or_else(|| JsValue::from_str("runtime branch has expired"))?;
        point.exchange(self);
        self.runtime_savepoints.insert(handle, point);
        Ok(())
    }

    #[wasm_bindgen(js_name = createRuntimeSavepoint)]
    pub fn create_runtime_savepoint(&mut self) -> Result<u32, JsValue> {
        if self.runtime_savepoints.len() >= 16 {
            return Err(JsValue::from_str("too many live runtime savepoints"));
        }
        let handle = self.next_runtime_savepoint.checked_add(1)
            .ok_or_else(|| JsValue::from_str("runtime savepoint handles exhausted"))?;
        self.next_runtime_savepoint = handle;
        self.runtime_savepoints.insert(handle, Box::new(RuntimeSavepoint::capture(self)));
        Ok(handle)
    }

    #[wasm_bindgen(js_name = restoreRuntimeSavepoint)]
    pub fn restore_runtime_savepoint(&mut self, handle: u32) -> Result<JsValue, JsValue> {
        let checkpoint = self.runtime_savepoints.remove(&handle)
            .ok_or_else(|| JsValue::from_str("runtime savepoint has expired"))?;
        checkpoint.restore(self);
        self.snapshot()
    }

    #[wasm_bindgen(js_name = releaseRuntimeSavepoint)]
    pub fn release_runtime_savepoint(&mut self, handle: u32) -> bool {
        self.runtime_savepoints.remove(&handle).is_some()
    }
}

#[cfg(test)]
mod trigger_acquisition_savepoint_contracts {
    use super::*;
    use ironsmith::ability::{Ability, AbilityKind};
    use ironsmith::continuous::{ContinuousEffect, Modification};
    use ironsmith::triggers::{Trigger, compute_trigger_identity};
    use ironsmith_core::{Color, ColorSet, LinkedExileDefinition, TextChange};

    #[test]
    fn native_savepoint_restores_captured_words_acquisition_and_turn_history() {
        let _ids = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["A".into(), "B".into()], 20, 1);
        let player = PlayerId(0);
        let program = ironsmith::resolution::ResolutionProgram::from_effects(vec![ironsmith::effect::Effect::gain_life(1)])
            .with_trigger_definition(LinkedExileDefinition([219; 32]));
        let ability = Ability::triggered(Trigger::spell_cast(Some(ironsmith::target::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            colors: Some(ColorSet::BLACK), ..Default::default()
        })), ironsmith::target::PlayerFilter::You), program);
        let definition = ironsmith::cards::builders::CardDefinitionBuilder::new(CardId::new(), "Retained trigger witness")
            .card_types(vec![CardType::Enchantment]).with_ability(ability).build();
        let source = wasm.game.create_object_from_definition(&definition, player, Zone::Battlefield);
        let spell = ironsmith::cards::builders::CardDefinitionBuilder::new(CardId::new(), "Black spell witness")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ironsmith::mana::ManaCost::from_symbols(vec![ironsmith::mana::ManaSymbol::Black])).build();
        let spell = wasm.game.create_object_from_definition(&spell, player, Zone::Stack);
        let event = ironsmith::triggers::TriggerEvent::new(
            ironsmith::events::spells::SpellCastEvent::new(spell, player, Zone::Hand), Default::default(),
        );
        let entry = ironsmith::triggers::check_triggers(&wasm.game, &event).into_iter()
            .find(|entry| entry.source == source).unwrap();
        let identity = entry.trigger_identity;
        let old_matcher = entry.ability.trigger.clone();
        wasm.game.record_trigger_fired(source, identity);
        wasm.game.record_triggered_ability_resolved(source, identity);
        wasm.trigger_queue.add(entry);
        let retained = RuntimeSavepoint::capture(&wasm);
        wasm.game.effect_store.continuous_effects.add_effect(ContinuousEffect::from_resolution(
            source, player, vec![source],
            Modification::RewriteText(TextChange::color(Color::Black, Color::Blue).unwrap()),
        ));
        wasm.game.refresh_continuous_state().unwrap();
        let chars = wasm.game.calculated_characteristics(source).unwrap();
        let AbilityKind::Triggered(changed) = &chars.abilities[0].kind else { unreachable!() };
        assert_eq!(compute_trigger_identity(changed), identity);
        assert_eq!(changed.trigger.downcast_ref::<ironsmith::triggers::SpellCastTrigger>().unwrap().filter.as_ref().unwrap().colors, Some(ColorSet::BLUE));
        wasm.trigger_queue.clear();
        wasm.game.move_object_by_effect(source, Zone::Graveyard).unwrap();
        retained.restore(&mut wasm);
        assert!(wasm.game.object(source).is_some());
        assert_eq!(wasm.game.trigger_fire_count_this_turn(source, identity), 1);
        assert_eq!(wasm.game.triggered_ability_resolution_count_this_turn(source, identity), 1);
        let restored = wasm.trigger_queue.take_all();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].trigger_identity, identity);
        assert_eq!(compute_trigger_identity(&restored[0].ability), identity);
        assert_eq!(restored[0].ability.trigger.downcast_ref::<ironsmith::triggers::SpellCastTrigger>().unwrap().filter.as_ref().unwrap().colors, Some(ColorSet::BLACK));
        assert_eq!(old_matcher.downcast_ref::<ironsmith::triggers::SpellCastTrigger>().unwrap().filter.as_ref().unwrap().colors, Some(ColorSet::BLACK));
        let chars = wasm.game.calculated_characteristics(source).unwrap();
        let AbilityKind::Triggered(current) = &chars.abilities[0].kind else { unreachable!() };
        assert_eq!(compute_trigger_identity(current), identity);
    }
}
