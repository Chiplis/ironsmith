/// An exact owned snapshot; no checkpoint reconstruction or live-state writes
/// occur while the search is running. The worker yields between step calls.
pub(super) struct PriorityAnalysisJob {
    token: String,
    key: SnapshotCacheKey,
    game: GameState,
    player: PlayerId,
    candidates: std::collections::VecDeque<PriorityCandidate>,
    actions: Vec<LegalAction>,
    provisional_actions: Vec<LegalAction>,
    presentation_actions: Vec<LegalAction>,
    /// A candidate ran out of search budget with a meaningful action still
    /// neither proven nor ruled out.
    unresolved: bool,
    /// Those actions: offered as payment unknown, never as unaffordable.
    unknown_actions: Vec<LegalAction>,
    role: PriorityShardRole,
}

pub(crate) struct PriorityAnalysisStep {
    pub(crate) finished: bool,
    /// Whether this step replaced the published priority menu.
    published: bool,
    /// What a helper shard learned in this step, for the lead to merge.
    report: Option<PriorityShardReport>,
}

/// One menu's candidate sources can be split across replicas of the same
/// snapshot, one shard each. Every replica builds the same ordered candidate
/// list, so ownership needs no coordination: the nth distinct source belongs
/// to shard `n % shards`, and the sourceless global candidates to shard 0.
/// A candidate's result depends only on the snapshot, so the merged menu
/// holds exactly the actions a single replica would have found.
enum PriorityShardRole {
    /// Analyses every candidate and publishes the menu.
    Whole,
    /// Analyses shard 0, merges the helpers' reports and publishes the menu.
    Lead {
        /// Helper shards that have not sent their final report.
        pending_helpers: usize,
        players: Vec<PlayerId>,
        /// Actions this replica already holds, by the reference a report names them with.
        known: Vec<(PriorityActionRef, LegalAction)>,
        /// Sources taken back from a helper whose report could not be resolved.
        reclaimed: std::collections::HashSet<ObjectId>,
    },
    /// Analyses its own shard and reports it. Never publishes a menu.
    Helper {
        reported_actions: usize,
        reported_presentation: usize,
        reported_unresolved: bool,
        reported_unknown: usize,
        /// Sources completed since the last report.
        settled: Vec<u64>,
    },
}

/// What a helper learned since its previous report. Legal actions cross to
/// the lead as the same references the menu publishes them under.
#[derive(Debug, Default, Serialize, Deserialize)]
struct PriorityShardReport {
    proven: Vec<(Option<u64>, PriorityActionRef)>,
    presented: Vec<(Option<u64>, PriorityActionRef)>,
    #[serde(default)]
    unknown: Vec<(Option<u64>, PriorityActionRef)>,
    /// Sources whose every candidate completed: their unproven offers retire.
    settled: Vec<u64>,
    unresolved: bool,
    finished: bool,
}

#[derive(Serialize)]
struct PriorityShardStepView {
    finished: bool,
    report: String,
}

impl PriorityAnalysisJob {
    fn pending_helpers(&self) -> usize {
        match &self.role {
            PriorityShardRole::Lead { pending_helpers, .. } => *pending_helpers,
            _ => 0,
        }
    }

    fn published_lengths(&self) -> (usize, usize, usize) {
        (self.actions.len(), self.provisional_actions.len(), self.presentation_actions.len())
    }

    /// A helper's news since its last report; None when there is none to send.
    fn take_shard_report(&mut self, finished: bool) -> Option<PriorityShardReport> {
        let PriorityShardRole::Helper { reported_actions, reported_presentation, reported_unresolved, reported_unknown, settled } = &mut self.role else {
            return None;
        };
        let entry = |action: &LegalAction| (
            ironsmith::decision::legal_action_source(action).map(|source| source.0),
            priority_action_ref(action),
        );
        let report = PriorityShardReport {
            proven: self.actions[*reported_actions..].iter().map(entry).collect(),
            presented: self.presentation_actions[*reported_presentation..].iter().map(entry).collect(),
            unknown: self.unknown_actions[*reported_unknown..].iter().map(entry).collect(),
            settled: std::mem::take(settled),
            unresolved: self.unresolved,
            finished,
        };
        let news = finished || !report.proven.is_empty() || !report.presented.is_empty() || !report.unknown.is_empty()
            || !report.settled.is_empty() || report.unresolved != *reported_unresolved;
        *reported_actions = self.actions.len();
        *reported_presentation = self.presentation_actions.len();
        *reported_unresolved = self.unresolved;
        *reported_unknown = self.unknown_actions.len();
        news.then_some(report)
    }

    /// Merge a helper's report into the lead's lists. A reference this replica
    /// cannot resolve never drops an action: the lead analyses that source itself.
    fn merge_shard_report(&mut self, report: PriorityShardReport) -> Result<(), ironsmith::effects::ExecutionError> {
        let PriorityShardRole::Lead { pending_helpers, players, known, reclaimed } = &mut self.role else {
            return Ok(());
        };
        let game = &self.game;
        let mut resolve = |source: Option<u64>, reference: &PriorityActionRef, reclaimed: &mut std::collections::HashSet<ObjectId>| {
            let lookup = |known: &[(PriorityActionRef, LegalAction)]| known.iter()
                .find(|(candidate, _)| candidate == reference).map(|(_, action)| action.clone());
            if let Some(action) = lookup(known) { return Ok(Some(action)); }
            // Sourceless actions come from the global candidates, which the lead runs.
            let Some(source) = source.map(ObjectId::from_raw) else { return Ok(None); };
            if reclaimed.contains(&source) { return Ok(None); }
            // The seeded menu did not list this source yet. Derive its offers
            // the way a dispatched reference is resolved.
            for player in players.iter() {
                for action in ironsmith::decision::compute_actions_assuming_mana_for_presentation(game, *player, Some(source))? {
                    let reference = priority_action_ref(&action);
                    if !known.iter().any(|(candidate, held)| *candidate == reference && *held == action) {
                        known.push((reference, action));
                    }
                }
            }
            let action = lookup(known);
            if action.is_none() { reclaimed.insert(source); }
            Ok::<_, ironsmith::effects::ExecutionError>(action)
        };
        let already_reclaimed = reclaimed.clone();
        for (source, reference) in &report.presented {
            if let Some(action) = resolve(*source, reference, reclaimed)?
                && !self.presentation_actions.contains(&action) { self.presentation_actions.push(action); }
        }
        for (source, reference) in &report.proven {
            if let Some(action) = resolve(*source, reference, reclaimed)?
                && !self.actions.contains(&action) { self.actions.push(action); }
        }
        for (source, reference) in &report.unknown {
            if let Some(action) = resolve(*source, reference, reclaimed)?
                && !self.unknown_actions.contains(&action) { self.unknown_actions.push(action); }
        }
        let mut taken_back: Vec<_> = reclaimed.difference(&already_reclaimed).copied().collect();
        taken_back.sort_unstable();
        for source in taken_back {
            for player in players.iter() {
                self.candidates.push_back(PriorityCandidate::new(*player, Some(source)));
            }
        }
        for source in report.settled.into_iter().map(ObjectId::from_raw) {
            if reclaimed.contains(&source) { continue; }
            self.provisional_actions.retain(|action| ironsmith::decision::legal_action_source(action) != Some(source));
        }
        self.unresolved |= report.unresolved;
        if report.finished { *pending_helpers = pending_helpers.saturating_sub(1); }
        Ok(())
    }
}

struct PriorityCandidate {
    player: PlayerId,
    source: Option<ObjectId>,
    session: ironsmith::decision::ManaAnalysisSession,
    work_units: usize,
    presentation_checked: bool,
}

impl PriorityCandidate {
    fn new(player: PlayerId, source: Option<ObjectId>) -> Self {
        Self { player, source, session: ironsmith::decision::ManaAnalysisSession::menu_bound(), work_units: 0, presentation_checked: false }
    }
}

/// Search units one candidate may spend before its payment is left unknown.
/// Ordinary boards settle a candidate in a handful of units; a search that
/// has not found a payment by now is proving a negative the slow way.
const PRIORITY_CANDIDATE_WORK_CAP: usize = 128;

/// With retention or conversion, floating mana is itself useful at a stop.
/// Evaluate conversion once per menu, only when a mana action exists.
fn meaningful_at_stop(game: &GameState, player: PlayerId) -> impl Fn(&LegalAction) -> bool + '_ {
    use ironsmith::ability::ActivatedAbilityRuntimeExt;
    let converts = std::cell::OnceCell::new();
    move |action| {
        let LegalAction::ActivateManaAbility { source, ability_index } = action else {
            return !matches!(action, LegalAction::PassPriority);
        };
        if *converts.get_or_init(|| {
            game.battlefield.iter().any(|id| {
                game.object_has_static_ability_id(*id, StaticAbilityId::ConvertUnspentMana)
                    && game.current_controller(*id) == Some(player)
            })
        }) {
            return true;
        }
        let Some(scopes) = game.effect_store.cant_effects.retained_mana_scopes(player) else {
            return false;
        };
        if scopes.contains(&None) {
            return true;
        }
        // Keep the stop for variable or unknown outputs. For known colors,
        // a source producing only mana that will empty can still be skipped.
        let Some(ironsmith::AbilityKind::Activated(ability)) =
            game.current_ability(*source, *ability_index).map(|ability| ability.kind)
        else {
            return true;
        };
        let symbols = ability.inferred_mana_symbols(game, *source, player);
        symbols.is_empty() || symbols.iter().any(|symbol| scopes.contains(&symbol.unit_color()))
    }
}

/// Whether the priority player has a meaningful action at this stop.
/// None while the payment analysis could still change the answer, including a
/// pass-only placeholder whose eligibility was never computed.
pub(super) fn priority_can_act(game: &GameState, ctx: &ironsmith::decisions::context::PriorityContext) -> Option<bool> {
    let meaningful = meaningful_at_stop(game, ctx.player);
    let proven = |action: &LegalAction| ctx.payment_proven_actions.as_ref()
        .is_none_or(|proven| proven.contains(action));
    if ctx.actions.iter().any(|action| meaningful(action) && proven(action)) {
        return Some(true);
    }
    if ctx.payment_unresolved { return Some(true); }
    if ctx.analysis_complete { return Some(false); }
    ctx.payment_proven_actions.as_ref()?;
    let eligible = ctx.actions.iter().chain(&ctx.presentation_actions).any(meaningful);
    (!eligible).then_some(false)
}

impl WasmGame {
    /// Test-facing form of `advance_priority_analysis_step`.
    #[cfg(test)]
    fn advance_priority_analysis(&mut self, token: &str, budget: usize) -> Result<Option<bool>, ironsmith::game_loop::GameLoopError> {
        Ok(self.advance_priority_analysis_step(token, budget)?.map(|step| step.finished))
    }

    /// One candidate source per call. A step that neither proves an action,
    /// retires a provisional one, nor finishes leaves the published menu as
    /// it was: rebuilding, re-keying and re-encoding an identical decision on
    /// every candidate is a fixed cost paid once per object on the board.
    pub(crate) fn advance_priority_analysis_step(&mut self, token: &str, budget: usize) -> Result<Option<PriorityAnalysisStep>, ironsmith::game_loop::GameLoopError> {
        let Some(mut job) = self.priority_analysis_job.take() else {
            return Ok(None);
        };
        if job.token != token || job.key != self.priority_analysis_key() {
            return Ok(None);
        }
        let Some(mut candidate) = job.candidates.pop_front() else {
            // A lead with nothing left of its own waits for its helpers; a
            // helper with an empty shard still owes its final report.
            let finished = job.pending_helpers() == 0;
            let report = job.take_shard_report(finished);
            if !finished { self.priority_analysis_job = Some(job); }
            return Ok(Some(PriorityAnalysisStep { finished, published: false, report }));
        };
        let published_before = job.published_lengths();
        let id_counters = snapshot_id_counters();
        if !candidate.presentation_checked {
            let eligible = match candidate.source {
                Some(source) => ironsmith::decision::compute_actions_assuming_mana_for_presentation(
                    &job.game, candidate.player, Some(source),
                ),
                None => Ok(Vec::new()),
            };
            restore_id_counters(id_counters);
            for action in eligible.map_err(ironsmith::game_loop::GameLoopError::from)? {
                if !job.presentation_actions.contains(&action) { job.presentation_actions.push(action); }
            }
            candidate.presentation_checked = true;
        }
        let (actions, complete) = candidate.session.run_for_game(&job.game, budget.clamp(1, 64), || {
            match candidate.source {
                Some(source) => ironsmith::decision::compute_actions_for_source(&job.game, candidate.player, Some(source)),
                None => ironsmith::decision::compute_global_actions(&job.game, candidate.player),
            }
        });
        restore_id_counters(id_counters);
        self.last_analysis_slice_nodes = candidate.session.last_slice_nodes();
        // A suspended slice that popped no node still counts, so a candidate
        // that never settles reaches the cap below.
        candidate.work_units = candidate.work_units.saturating_add(
            if complete { self.last_analysis_slice_nodes } else { self.last_analysis_slice_nodes.max(1) });
        if let Some(error) = candidate.session.failure().cloned() {
            // A failed candidate cannot become a completed negative entry or
            // a permanently pending retry. Leave the published menu explicitly
            // incomplete and surface the original typed error to the host.
            return Err(ironsmith::game_loop::GameLoopError::from(error));
        }
        let actions = actions.map_err(ironsmith::game_loop::GameLoopError::from)?;
        // Each positive result has a proven payment even when another method
        // for this source is still searching. Publish free/alternative routes
        // immediately rather than holding them behind the normal mana cost.
        for action in actions {
            if !job.actions.contains(&action) { job.actions.push(action); }
        }
        if complete {
            if !job.candidates.iter().any(|other| other.source == candidate.source) {
                job.provisional_actions.retain(|action| ironsmith::decision::legal_action_source(action) != candidate.source);
                if let (PriorityShardRole::Helper { settled, .. }, Some(source)) = (&mut job.role, candidate.source) {
                    settled.push(source.0);
                }
            }
        } else if candidate.work_units >= PRIORITY_CANDIDATE_WORK_CAP {
            // An unfinished payment search is unknown: neither payable nor
            // unaffordable. The source's actions stay offered as unproven
            // (never highlighted as payable), the stop is kept so the player
            // can still try one, and the rest of the menu can complete.
            let meaningful = meaningful_at_stop(&job.game, candidate.player);
            let unknown: Vec<_> = job.presentation_actions.iter().filter(|action| {
                ironsmith::decision::legal_action_source(action) == candidate.source
                    && meaningful(action)
                    && !job.actions.contains(action)
            }).cloned().collect();
            if !unknown.is_empty() {
                job.unresolved = true;
                for action in unknown {
                    if !job.unknown_actions.contains(&action) { job.unknown_actions.push(action); }
                }
            }
        } else {
            // Rotate unresolved cards: one search cannot consume every slice.
            job.candidates.push_back(candidate);
        }
        if matches!(job.role, PriorityShardRole::Helper { .. }) {
            let finished = job.candidates.is_empty();
            let report = job.take_shard_report(finished);
            if !finished { self.priority_analysis_job = Some(job); }
            return Ok(Some(PriorityAnalysisStep { finished, published: false, report }));
        }
        self.publish_priority_analysis(job, published_before)
    }

    /// Merge one helper report into the lead's menu. None means the job is
    /// stale, or this replica is not the lead of a sharded analysis.
    pub(crate) fn absorb_priority_analysis_shard(&mut self, token: &str, report: &str) -> Result<Option<PriorityAnalysisStep>, ironsmith::game_loop::GameLoopError> {
        let Some(mut job) = self.priority_analysis_job.take() else {
            return Ok(None);
        };
        if job.token != token || job.key != self.priority_analysis_key() {
            return Ok(None);
        }
        if !matches!(job.role, PriorityShardRole::Lead { .. }) {
            self.priority_analysis_job = Some(job);
            return Ok(None);
        }
        let Ok(report) = serde_json::from_str::<PriorityShardReport>(report) else {
            return Ok(None);
        };
        let published_before = job.published_lengths();
        let id_counters = snapshot_id_counters();
        let merged = job.merge_shard_report(report);
        restore_id_counters(id_counters);
        merged.map_err(ironsmith::game_loop::GameLoopError::from)?;
        self.publish_priority_analysis(job, published_before)
    }

    /// Publish the job's menu if it changed or the analysis finished.
    fn publish_priority_analysis(&mut self, mut job: Box<PriorityAnalysisJob>, published_before: (usize, usize, usize)) -> Result<Option<PriorityAnalysisStep>, ironsmith::game_loop::GameLoopError> {
        let finished = job.candidates.is_empty() && job.pending_helpers() == 0;
        // The three lists only grow (actions, presentation) or shrink
        // (provisional), so equal lengths mean an identical menu.
        let unchanged = published_before == job.published_lengths();
        if !finished && unchanged {
            self.priority_analysis_job = Some(job);
            return Ok(Some(PriorityAnalysisStep { finished: false, published: false, report: None }));
        }
        let mut displayed = job.actions.clone();
        for action in &job.provisional_actions { if !displayed.contains(action) { displayed.push(action.clone()); } }
        let mut ctx = ironsmith::decisions::context::PriorityContext::new(
            &job.game, job.player, displayed,
        ).map_err(ironsmith::effects::ExecutionError::ContinuousDiscovery)?;
        ctx.presentation_actions = job.presentation_actions.clone();
        ctx.payment_unresolved = job.unresolved;
        ctx.payment_unknown_actions = job.unknown_actions.iter()
            .filter(|action| !job.actions.contains(action)).cloned().collect();
        ctx.analysis_complete = finished;
        ctx.payment_proven_actions = Some(job.actions.clone());
        self.pending_decision = Some(DecisionContext::Priority(ctx));
        self.cached_snapshot = None;
        if !finished {
            // Publishing a partial menu changes the decision hash, not the game.
            job.key = self.priority_analysis_key();
            self.priority_analysis_job = Some(job);
        }
        Ok(Some(PriorityAnalysisStep { finished, published: true, report: None }))
    }

    fn current_non_mana_eligibility(&self, cached: &[LegalAction]) -> Result<Vec<LegalAction>, ironsmith::effects::ExecutionError> {
        if cached.is_empty() { return Ok(Vec::new()); }
        let counters = snapshot_id_counters();
        let result = (|| {
            let mut eligible = Vec::new();
            for actor in self.game.priority_team_players() {
                let mut sources: Vec<_> = cached.iter().filter_map(ironsmith::decision::legal_action_source).collect();
                sources.sort_unstable();
                sources.dedup();
                for source in sources {
                    eligible.extend(ironsmith::decision::compute_actions_assuming_mana_for_presentation(&self.game, actor, Some(source))?);
                }
            }
            Ok(eligible)
        })();
        restore_id_counters(counters);
        result
    }

    /// An automation snapshot (`dispatchForAutomation`) keeps the pending
    /// pass-only priority view: its caller passes or stops, and a stop reads
    /// `uiState`, which builds the presentation menu then. Such a snapshot is
    /// never reused from the cache as a full one.
    pub(super) fn refresh_priority_presentation_unless_automating(&mut self) -> Result<(), ironsmith::effects::ExecutionError> {
        if self.automation_snapshot {
            self.cached_snapshot = None;
            return Ok(());
        }
        self.refresh_priority_affordability_display()
    }

    fn refresh_priority_affordability_display(&mut self) -> Result<(), ironsmith::effects::ExecutionError> {
        let Some(DecisionContext::Priority(ctx)) = self.pending_decision.as_ref() else { return Ok(()); };
        if self.pregame.is_some() { return Ok(()); }
        let player = ctx.player;
        let cached = self.priority_affordability_cache.get(&player).cloned().unwrap_or_default();
        if ctx.analysis_complete {
            let key = self.priority_analysis_key();
            if self.priority_affordability_completed_key.as_ref() == Some(&key) { return Ok(()); }
            let confirmed = ctx.actions.to_vec();
            self.remember_confirmed_affordability(player, confirmed)?;
            self.priority_affordability_seed_key = None;
            self.priority_affordability_completed_key = Some(key);
            return Ok(());
        }
        if self.priority_analysis_job.is_some() || ctx.actions.as_ref() != [LegalAction::PassPriority] { return Ok(()); }
        let mut key = self.priority_analysis_key();
        key.pending_decision_hash = 0;
        // The key ignores the decision, so priority moving to another seat on an
        // unchanged board keeps it; only a menu already seeded may skip.
        if self.priority_affordability_seed_key.as_ref() == Some(&key) && ctx.payment_proven_actions.is_some() { return Ok(()); }
        // Publish every currently eligible source before payment searches start.
        // A newly drawn/created card has no previous affordability cache entry.
        let counters = snapshot_id_counters();
        let eligible = (|| {
            let mut eligible = Vec::new();
            for actor in self.game.priority_team_players() {
                eligible.extend(ironsmith::decision::compute_actions_assuming_mana_for_presentation(
                    &self.game, actor, None,
                )?);
            }
            Ok::<_, ironsmith::effects::ExecutionError>(eligible)
        })();
        restore_id_counters(counters);
        let eligible = eligible?;
        // Land plays have no mana payment to prove. The eligibility query
        // already checked timing, zone permissions, prohibitions, and the
        // player's land allowance, so publish them before background analysis.
        let mut proven = vec![LegalAction::PassPriority];
        for action in &eligible {
            if matches!(action, LegalAction::PlayLand { .. } | LegalAction::PlayLandBackFace { .. })
                && !proven.contains(action) {
                proven.push(action.clone());
            }
        }
        let mut displayed = proven.clone();
        for action in cached {
            if eligible.contains(&action) && !displayed.contains(&action) { displayed.push(action); }
        }
        let mut ctx = ironsmith::decisions::context::PriorityContext::new(&self.game, player, displayed)
            .map_err(ironsmith::effects::ExecutionError::ContinuousDiscovery)?;
        ctx.analysis_complete = false;
        ctx.payment_proven_actions = Some(proven);
        ctx.presentation_actions = eligible;
        self.pending_decision = Some(DecisionContext::Priority(ctx));
        self.priority_affordability_seed_key = Some(key);
        self.priority_affordability_completed_key = None;
        Ok(())
    }

    fn remember_confirmed_affordability(&mut self, player: PlayerId, confirmed: Vec<LegalAction>) -> Result<(), ironsmith::effects::ExecutionError> {
        let cached = self.priority_affordability_cache.get(&player).cloned().unwrap_or_default();
        let eligible = self.current_non_mana_eligibility(&cached)?;
        // Timing/target restrictions supply no new affordability result.
        let mut retained: Vec<_> = cached.into_iter().filter(|action| {
            let source_exists = ironsmith::decision::legal_action_source(action)
                .is_none_or(|source| self.game.object(source).is_some());
            source_exists && (!eligible.contains(action) || confirmed.contains(action))
        }).collect();
        for action in confirmed {
            if !matches!(action, LegalAction::PassPriority) && !retained.contains(&action) { retained.push(action); }
        }
        self.priority_affordability_cache.insert(player, retained);
        self.priority_affordability_seed_key = None;
        Ok(())
    }

    fn priority_analysis_key(&self) -> SnapshotCacheKey {
        self.snapshot_cache_key(None, false, None, &None)
    }
}

#[wasm_bindgen]
impl WasmGame {
    /// Local worker results update presentation affordability only. These
    /// references never become authoritative legal actions or bypass payment.
    #[wasm_bindgen(js_name = rememberPriorityAffordability)]
    pub fn remember_priority_affordability(&mut self, references: JsValue) -> Result<(), JsValue> {
        let Some(DecisionContext::Priority(ctx)) = self.pending_decision.clone() else { return Ok(()); };
        let player = ctx.player;
        let references: Vec<PriorityActionRef> = serde_wasm_bindgen::from_value(references)
            .map_err(|error| JsValue::from_str(&format!("invalid affordability references: {error}")))?;
        let mut confirmed = Vec::new();
        let counters = snapshot_id_counters();
        let result = (|| {
            for reference in &references {
                if let Some(action) = resolve_priority_action(&self.game, &ctx, None, Some(reference))?
                    && !confirmed.contains(&action) {
                    confirmed.push(action);
                }
            }
            self.remember_confirmed_affordability(player, confirmed)
        })();
        restore_id_counters(counters);
        result.map_err(|error| JsValue::from_str(&format!("affordability cache refresh failed: {error}")))
    }

    #[wasm_bindgen(js_name = setDeferredPriorityAnalysis)]
    pub fn set_deferred_priority_analysis(&mut self, enabled: bool) {
        ironsmith::game_loop::set_priority_analysis_deferred(enabled);
        self.priority_analysis_job = None;
        self.inspector_analysis_job = None;
    }

    /// Node pops consumed by the most recent analysis slice. Compared against
    /// the budget that was requested, this separates search cost from the fixed
    /// per-slice cost of rebuilding the menu.
    #[wasm_bindgen(js_name = lastAnalysisSliceNodes)]
    pub fn last_analysis_slice_nodes(&self) -> usize {
        self.last_analysis_slice_nodes
    }

    /// Read-only profiling metadata for unresolved candidates in this exact job.
    /// Opaque object IDs and consumed work expose neither card text nor speculative
    /// legality, and querying this does not advance or reconstruct the snapshot.
    #[wasm_bindgen(js_name = priorityAnalysisProgress)]
    pub fn priority_analysis_progress(&self) -> Result<JsValue, JsValue> {
        let rows: Vec<_> = self.priority_analysis_job.as_ref().into_iter()
            .flat_map(|job| job.candidates.iter())
            .map(|candidate| serde_json::json!({
                "player": candidate.player.0,
                "source": candidate.source.map(|source| source.0),
                "workUnits": candidate.work_units,
            })).collect();
        serde_wasm_bindgen::to_value(&rows)
            .map_err(|error| JsValue::from_str(&format!("analysis progress encode failed: {error}")))
    }

    #[wasm_bindgen(js_name = priorityAnalysisIdentity)]
    pub fn priority_analysis_identity(&self) -> String {
        format!("{:?}", self.priority_analysis_key())
    }

    #[wasm_bindgen(js_name = cancelPriorityAnalysis)]
    pub fn cancel_priority_analysis(&mut self) {
        self.priority_analysis_job = None;
        self.inspector_analysis_job = None;
    }

    /// "I can act" stops for automation snapshots, whose pass-only menu never
    /// computed eligibility. False only when no announcement is eligible even
    /// with mana assumed; null leaves the answer to the payment analysis.
    #[wasm_bindgen(js_name = getPriorityCanAct)]
    pub fn get_priority_can_act(&self) -> Result<JsValue, JsValue> {
        let Some(DecisionContext::Priority(ctx)) = self.pending_decision.as_ref() else {
            return Ok(JsValue::NULL);
        };
        if self.pregame.is_some() { return Ok(JsValue::NULL); }
        if let Some(known) = priority_can_act(&self.game, ctx) { return Ok(JsValue::from_bool(known)); }
        if ctx.payment_proven_actions.is_some() { return Ok(JsValue::NULL); }
        let counters = snapshot_id_counters();
        let eligible = (|| {
            let mut eligible = Vec::new();
            for actor in self.game.priority_team_players() {
                eligible.extend(ironsmith::decision::compute_actions_assuming_mana_for_presentation(
                    &self.game, actor, None,
                )?);
            }
            Ok::<_, ironsmith::effects::ExecutionError>(eligible)
        })();
        restore_id_counters(counters);
        let eligible = eligible.map_err(|error| JsValue::from_str(&format!("priority eligibility failed: {error}")))?;
        Ok(if !eligible.iter().any(meaningful_at_stop(&self.game, ctx.player)) {
            JsValue::FALSE
        } else if eligible.iter().any(|action| matches!(action,
            LegalAction::PlayLand { .. } | LegalAction::PlayLandBackFace { .. })) {
            // Land plays have no payment to prove.
            JsValue::TRUE
        } else {
            JsValue::NULL
        })
    }

    #[wasm_bindgen(js_name = hasPriorityDecision)]
    pub fn has_priority_decision(&self) -> bool {
        matches!(self.pending_decision, Some(DecisionContext::Priority(_))) && self.pregame.is_none()
    }

    #[wasm_bindgen(js_name = priorityAnalysisPending)]
    pub fn priority_analysis_pending(&self) -> bool {
        matches!(self.pending_decision.as_ref(), Some(DecisionContext::Priority(ctx)) if !ctx.analysis_complete)
            && self.pregame.is_none()
    }

    #[wasm_bindgen(js_name = beginPriorityAnalysis)]
    pub fn begin_priority_analysis(&mut self, token: String) -> bool {
        self.begin_priority_analysis_shard(token, 0, 1)
    }

    /// Begin one shard of an analysis that `shards` replicas of this snapshot
    /// share. Shard 0 leads: step it with `stepPriorityAnalysis` and hand it
    /// the others' reports through `absorbPriorityAnalysisShard`. The others
    /// are stepped with `stepPriorityAnalysisShard`.
    #[wasm_bindgen(js_name = beginPriorityAnalysisShard)]
    pub fn begin_priority_analysis_shard(&mut self, token: String, shard: usize, shards: usize) -> bool {
        let shards = shards.max(1);
        if shard >= shards { return false; }
        let Some(DecisionContext::Priority(ctx)) = self.pending_decision.as_ref() else {
            return false;
        };
        if ctx.analysis_complete || self.pregame.is_some() {
            return false;
        }
        let mut candidates = std::collections::VecDeque::new();
        let players: Vec<_> = self.game.priority_team_players().into_iter().collect();
        // A permanent with nothing to activate, cast or turn up is checked
        // once here instead of by two whole-board computations of its own.
        let battlefield: Vec<_> = self.game.battlefield.iter().copied()
            .filter(|id| !ctx.actions.iter().any(|action| ironsmith::decision::legal_action_source(action) == Some(*id)))
            .collect();
        let inert = ironsmith::decision::priority_analysis_inert_sources(&self.game, &players, &battlefield);
        #[cfg(any(debug_assertions, test))]
        if battlefield.len() <= 64 {
            let counters = snapshot_id_counters();
            for &player in &players {
                for &source in &inert {
                    let presented = ironsmith::decision::compute_actions_assuming_mana_for_presentation(&self.game, player, Some(source));
                    let paid = ironsmith::decision::compute_actions_for_source(&self.game, player, Some(source));
                    let only_pass = |actions: &Result<Vec<LegalAction>, _>| actions.as_ref()
                        .is_ok_and(|actions| actions.iter().all(|action| matches!(action, LegalAction::PassPriority)));
                    assert!(only_pass(&presented) && only_pass(&paid),
                        "inert analysis source {source:?} offers {presented:?} / {paid:?}");
                }
            }
            restore_id_counters(counters);
        }
        // An inert source's computations offer only Pass priority, which its
        // step would add to the lists when it is the first candidate.
        let mut actions = ctx.payment_proven_actions.clone().unwrap_or_else(|| vec![LegalAction::PassPriority]);
        let mut presentation_actions = ctx.presentation_actions.clone();
        if let Some(&first) = players.first()
            && let Some(source) = ironsmith::decision::priority_analysis_sources(&self.game, first).first().copied()
            && inert.contains(&source)
        {
            let counters = snapshot_id_counters();
            let presented = ironsmith::decision::compute_actions_assuming_mana_for_presentation(&self.game, first, Some(source));
            let paid = ironsmith::decision::compute_actions_for_source(&self.game, first, Some(source));
            restore_id_counters(counters);
            for action in presented.unwrap_or_default() {
                if !presentation_actions.contains(&action) { presentation_actions.push(action); }
            }
            for action in paid.unwrap_or_default() {
                if !actions.contains(&action) { actions.push(action); }
            }
        }
        for &player in &players {
            for source in ironsmith::decision::priority_analysis_sources(&self.game, player) {
                if inert.contains(&source) {
                    continue;
                }
                candidates.push_back(PriorityCandidate::new(player, Some(source)));
            }
            candidates.push_back(PriorityCandidate::new(player, None));
        }
        if shards > 1 {
            let mut owners = std::collections::HashMap::new();
            candidates.retain(|candidate| {
                let next = owners.len() % shards;
                candidate.source.map_or(0, |source| *owners.entry(source).or_insert(next)) == shard
            });
        }
        let provisional_actions: Vec<LegalAction> = ctx.actions.iter()
            .filter(|action| !matches!(action, LegalAction::PassPriority)).cloned().collect();
        let role = if shards == 1 {
            PriorityShardRole::Whole
        } else if shard == 0 {
            PriorityShardRole::Lead {
                pending_helpers: shards - 1,
                players,
                known: presentation_actions.iter().chain(&provisional_actions).chain(&actions)
                    .map(|action| (priority_action_ref(action), action.clone())).collect(),
                reclaimed: std::collections::HashSet::new(),
            }
        } else {
            PriorityShardRole::Helper {
                reported_actions: actions.len(),
                reported_presentation: presentation_actions.len(),
                reported_unresolved: false,
                reported_unknown: 0,
                settled: Vec::new(),
            }
        };
        self.priority_analysis_job = Some(Box::new(PriorityAnalysisJob {
            token,
            key: self.priority_analysis_key(),
            game: self.game.clone(),
            player: ctx.player,
            candidates,
            actions,
            presentation_actions,
            provisional_actions,
            unresolved: false,
            unknown_actions: Vec::new(),
            role,
        }));
        true
    }

    /// Whether this lead has finished its own shard and now only waits for
    /// helper reports, so its caller should stop stepping until one arrives.
    #[wasm_bindgen(js_name = priorityAnalysisAwaitingShards)]
    pub fn priority_analysis_awaiting_shards(&self) -> bool {
        self.priority_analysis_job.as_ref()
            .is_some_and(|job| job.candidates.is_empty() && job.pending_helpers() > 0)
    }

    /// How many candidate sources a priority analysis of this snapshot would
    /// visit before inert ones are dropped: a cheap size for deciding how many
    /// replicas are worth waking.
    #[wasm_bindgen(js_name = priorityAnalysisWorkload)]
    pub fn priority_analysis_workload(&self) -> usize {
        if !self.priority_analysis_pending() { return 0; }
        self.game.priority_team_players().into_iter()
            .map(|player| ironsmith::decision::priority_analysis_sources(&self.game, player).len())
            .sum()
    }

    /// A helper shard's step. False means cancelled/stale and null means
    /// nothing new; otherwise `report` goes to the lead shard as it is.
    #[wasm_bindgen(js_name = stepPriorityAnalysisShard)]
    pub fn step_priority_analysis_shard(&mut self, token: String, budget: usize) -> Result<JsValue, JsValue> {
        let step = self.advance_priority_analysis_step(&token, budget)
            .map_err(|error| JsValue::from_str(&format!("priority action analysis failed: {error}")))?;
        let Some(step) = step else { return Ok(JsValue::FALSE); };
        let Some(report) = step.report else { return Ok(JsValue::NULL); };
        let report = serde_json::to_string(&report)
            .map_err(|error| JsValue::from_str(&format!("priority shard report encode failed: {error}")))?;
        serde_wasm_bindgen::to_value(&PriorityShardStepView { finished: step.finished, report })
            .map_err(|error| JsValue::from_str(&format!("priority shard report encode failed: {error}")))
    }

    /// The lead's side of `stepPriorityAnalysisShard`; answers like
    /// `stepPriorityAnalysis`.
    #[wasm_bindgen(js_name = absorbPriorityAnalysisShard)]
    pub fn absorb_priority_analysis_shard_report(&mut self, token: String, report: String) -> Result<JsValue, JsValue> {
        let step = self.absorb_priority_analysis_shard(&token, &report)
            .map_err(|error| JsValue::from_str(&format!("priority action analysis failed: {error}")))?;
        self.encode_priority_analysis_step(step)
    }

    /// False means cancelled/stale and null means this step changed nothing.
    /// Otherwise it returns the cumulative confirmed actions; analysis_complete
    /// distinguishes pending cards from proven unavailable cards.
    #[wasm_bindgen(js_name = stepPriorityAnalysis)]
    pub fn step_priority_analysis(
        &mut self,
        token: String,
        budget: usize,
    ) -> Result<JsValue, JsValue> {
        let step = self.advance_priority_analysis_step(&token, budget)
            .map_err(|error| JsValue::from_str(&format!("priority action analysis failed: {error}")))?;
        self.encode_priority_analysis_step(step)
    }

    fn encode_priority_analysis_step(&self, step: Option<PriorityAnalysisStep>) -> Result<JsValue, JsValue> {
        match step {
            None => return Ok(JsValue::FALSE),
            // Nothing new to show: callers keep their last decision and step again.
            Some(PriorityAnalysisStep { finished: false, published: false, .. }) => return Ok(JsValue::NULL),
            Some(_) => {}
        }
        let mut decision = DecisionView::from_context(
            &self.game,
            self.pending_decision.as_ref().unwrap(),
            self.perspective,
            self.active_viewed_cards.as_ref(),
            self.visible_undo_land_stable_id(self.is_cancelable()),
        );
        self.withhold_undraftable_turn_ups(Some(&mut decision));
        serde_wasm_bindgen::to_value(&decision).map_err(|error| {
            JsValue::from_str(&format!("priority analysis encode failed: {error}"))
        })
    }
}

#[cfg(test)]
mod priority_analysis_tests {
    use super::*;
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            ironsmith::game_loop::set_priority_analysis_deferred(self.0);
        }
    }
    fn fixture() -> (WasmGame, Restore) {
        let restore = Restore(ironsmith::game_loop::priority_analysis_deferred());
        let mut wasm = WasmGame::new_with_registry(CardRegistry::new());
        wasm.set_deferred_priority_analysis(true);
        let alice = PlayerId::from_index(0);
        wasm.game.turn.priority_player = Some(alice);
        wasm.pending_decision = Some(DecisionContext::Priority(
            ironsmith::game_loop::priority_context(&wasm.game, alice).expect("fixture has complete replacement state"),
        ));
        (wasm, restore)
    }
    fn main_phase_with(wasm: &mut WasmGame, name: &str, text: &str, zone: ironsmith::Zone) -> ObjectId {
        let alice = PlayerId::from_index(0);
        wasm.game.turn.active_player = alice;
        wasm.game.turn.phase = ironsmith::game_state::Phase::FirstMain;
        wasm.game.turn.step = None;
        let definition = ironsmith_registry_test::compile_to_runtime_definition(name, text, false).unwrap();
        wasm.game.create_object_from_definition(&definition, alice, zone)
    }

    #[test]
    fn presentation_assumes_mana_for_activations_that_also_tap_their_source() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let alice = PlayerId::from_index(0);
            let source = main_phase_with(&mut wasm, "Tapping draw stone",
                "Mana cost: {2}\nType: Artifact\n{2}, {T}: Draw a card.", ironsmith::Zone::Battlefield);
            let activation = |action: &LegalAction| matches!(action,
                LegalAction::ActivateAbility { source: id, .. } if *id == source);
            // No mana: the exact menu refuses it ...
            let exact = ironsmith::game_loop::analyze_priority_context(&wasm.game, alice).unwrap();
            assert!(!exact.actions.iter().any(activation));
            // ... while presentation assumes mana and offers it to announce.
            // The tap cost reserves its source, which used to route this check
            // into a full payment search on every deferred snapshot.
            let presented = ironsmith::decision::compute_actions_assuming_mana_for_presentation(
                &wasm.game, alice, Some(source)).unwrap();
            assert!(presented.iter().any(activation), "presented: {presented:?}");
        });
    }

    #[test]
    fn unaffordable_special_actions_are_offered_as_unproven_and_can_be_started() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let alice = PlayerId::from_index(0);
            let card = main_phase_with(&mut wasm, "Foretold probe",
                "Mana cost: {5}{U}\nType: Sorcery\nYou gain 1 life.\nForetell {1}{U}", ironsmith::Zone::Hand);
            let action = LegalAction::SpecialAction(
                ironsmith::special_actions::SpecialAction::Foretell { card_id: card });
            wasm.pending_decision = Some(DecisionContext::Priority(
                ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap()));
            wasm.refresh_priority_presentation_unless_automating().unwrap();
            assert!(wasm.begin_priority_analysis("unfunded".into()));
            while wasm.advance_priority_analysis("unfunded", 64).unwrap() == Some(false) {}
            let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_ref() else { panic!() };
            assert!(ctx.analysis_complete);
            assert!(!ctx.actions.contains(&action), "nothing can pay for it");
            assert!(ctx.presentation_actions.contains(&action));
            assert!(may_announce_unfunded(&action));
            assert_eq!(priority_can_act(&wasm.game, ctx), Some(false), "an action nothing can pay for never holds priority");
            let resolved = resolve_priority_action(&wasm.game, ctx, None, Some(&priority_action_ref(&action))).unwrap();
            assert_eq!(resolved, Some(action.clone()));
            // Another player's turn still rules it out.
            wasm.game.turn.active_player = PlayerId::from_index(1);
            let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_ref() else { panic!() };
            assert_eq!(resolve_priority_action(&wasm.game, ctx, None, Some(&priority_action_ref(&action))).unwrap(), None);
        });
    }

    #[test]
    fn phase_rules_retained_and_converted_mana_hold_priority() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let alice = PlayerId::from_index(0);
            for (text, expected) in [
                ("You don't lose unspent green mana as steps and phases end.", true),
                ("You don't lose unspent red mana as steps and phases end.", false),
                ("If you would lose unspent mana, that mana becomes red instead.", true),
            ] {
                let (mut wasm, _restore) = fixture();
                main_phase_with(&mut wasm, "Green source", "Type: Artifact\n{T}: Add {G}.", ironsmith::Zone::Battlefield);
                main_phase_with(&mut wasm, "Reservoir", &format!("Type: Enchantment\n{text}"), ironsmith::Zone::Battlefield);
                wasm.game.refresh_continuous_state().unwrap();
                wasm.game.update_cant_effects();
                let exact = ironsmith::game_loop::analyze_priority_context(&wasm.game, alice).unwrap();
                assert_eq!(priority_can_act(&wasm.game, &exact), Some(expected), "{text}");
            }
        });
    }

    #[test]
    fn can_act_waits_for_payment_proof_and_ignores_mana_abilities() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let alice = PlayerId::from_index(0);
            main_phase_with(&mut wasm, "Red source", "Type: Artifact\n{T}: Add {R}.", ironsmith::Zone::Battlefield);
            let can_act = |wasm: &mut WasmGame| {
                wasm.pending_decision = Some(DecisionContext::Priority(
                    ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap(),
                ));
                let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_ref() else { panic!() };
                let placeholder = priority_can_act(&wasm.game, ctx);
                wasm.refresh_priority_presentation_unless_automating().unwrap();
                let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_ref() else { panic!() };
                let seeded = priority_can_act(&wasm.game, ctx);
                assert!(wasm.begin_priority_analysis("can-act".into()));
                while wasm.advance_priority_analysis("can-act", 64).unwrap() == Some(false) {}
                let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_ref() else { panic!() };
                (placeholder, seeded, priority_can_act(&wasm.game, ctx))
            };
            assert_eq!(can_act(&mut wasm), (None, Some(false), Some(false)),
                "a mana ability alone is not something to do");
            main_phase_with(&mut wasm, "Tapping draw stone",
                "Mana cost: {2}\nType: Artifact\n{2}, {T}: Draw a card.", ironsmith::Zone::Battlefield);
            assert_eq!(can_act(&mut wasm), (None, None, Some(false)),
                "an eligible activation waits for its payment search, which fails with one source");
            wasm.game.player_mut(alice).unwrap().mana_pool.red = 2;
            assert_eq!(can_act(&mut wasm).2, Some(true));
        });
    }

    #[test]
    fn priority_passing_to_another_seat_on_an_unchanged_board_is_still_seeded() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let seat = |wasm: &mut WasmGame, index| {
                let player = PlayerId::from_index(index);
                wasm.game.turn.priority_player = Some(player);
                wasm.pending_decision = Some(DecisionContext::Priority(
                    ironsmith::game_loop::priority_context(&wasm.game, player).unwrap(),
                ));
                wasm.refresh_priority_presentation_unless_automating().unwrap();
                let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_ref() else { panic!() };
                priority_can_act(&wasm.game, ctx)
            };
            assert_eq!(seat(&mut wasm, 1), Some(false));
            assert_eq!(seat(&mut wasm, 0), Some(false), "the new seat's pass-only menu is seeded too");
        });
    }

    #[test]
    fn automation_snapshots_keep_the_pass_only_priority_view() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let alice = PlayerId::from_index(0);
            let spell = main_phase_with(&mut wasm, "Cheap sorcery",
                "Mana cost: {R}\nType: Sorcery\nYou gain 1 life.", ironsmith::Zone::Hand);
            wasm.game.player_mut(alice).unwrap().mana_pool.red = 1;
            wasm.pending_decision = Some(DecisionContext::Priority(
                ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap(),
            ));
            let presented = |wasm: &WasmGame| {
                let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_ref() else { panic!() };
                assert_eq!(ctx.actions.to_vec(), vec![LegalAction::PassPriority]);
                assert!(!ctx.analysis_complete);
                ctx.presentation_actions.iter().any(|action| matches!(action,
                    LegalAction::CastSpell { spell_id, .. } if *spell_id == spell))
            };
            wasm.automation_snapshot = true;
            wasm.refresh_priority_presentation_unless_automating().unwrap();
            assert!(!presented(&wasm), "an auto-passed snapshot skips the presentation menu");
            wasm.automation_snapshot = false;
            wasm.refresh_priority_presentation_unless_automating().unwrap();
            assert!(presented(&wasm), "the published snapshot still presents the castable spell");
        });
    }
    #[test]
    fn free_and_warp_methods_are_published_before_normal_payment_finishes() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            for free in [true, false] {
                let (mut wasm, _restore) = fixture();
                let alice = PlayerId::from_index(0);
                wasm.game.turn.active_player = alice;
                wasm.game.turn.phase = ironsmith::game_state::Phase::FirstMain;
                wasm.game.turn.step = None;
                let card = ironsmith::CardBuilder::new(ironsmith::ids::CardId::new(), "Early alternative")
                    .card_types(vec![ironsmith::types::CardType::Creature])
                    .mana_cost(ironsmith::mana::ManaCost::from_symbols(vec![ironsmith::ManaSymbol::Generic(5)]))
                    .build();
                let mut definition = ironsmith::cards::CardDefinition::new(card);
                if free {
                    let omniscience = ironsmith_registry_test::compile_to_runtime_definition(
                        "Omniscience", "Mana cost: {7}{U}{U}{U}\nType: Enchantment\nYou may cast spells from your hand without paying their mana costs.", false,
                    ).unwrap();
                    wasm.game.create_object_from_definition(&omniscience, alice, ironsmith::Zone::Battlefield);
                } else {
                    definition.alternative_casts.push(ironsmith::alternative_cast::AlternativeCastingMethod::Warp {
                        descriptive: false,
                        cost: ironsmith::mana::ManaCost::from_symbols(vec![ironsmith::ManaSymbol::Generic(2), ironsmith::ManaSymbol::Red]),
                        additional_cost: ironsmith::cost::TotalCost::free(),
                    });
                }
                wasm.game.player_mut(alice).unwrap().mana_pool.red = 3;
                let spell = wasm.game.create_object_from_definition(&definition, alice, ironsmith::Zone::Hand);
                wasm.pending_decision = Some(DecisionContext::Priority(
                    ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap(),
                ));
                let view = DecisionView::from_context(&wasm.game, wasm.pending_decision.as_ref().unwrap(), alice, None, None);
                let DecisionView::Priority { actions, .. } = view else { panic!() };
                assert!(!actions.iter().any(|action| action.object_id == Some(spell.0)),
                    "rendering must not enumerate undiscovered prices");
                assert!(wasm.begin_priority_analysis("early-method".into()));
                assert_eq!(wasm.advance_priority_analysis("early-method", 1).unwrap(), Some(false));
                let view = DecisionView::from_context(&wasm.game, wasm.pending_decision.as_ref().unwrap(), alice, None, None);
                let DecisionView::Priority { actions, .. } = view else { panic!() };
                let prices: Vec<_> = actions.iter().filter(|action| action.object_id == Some(spell.0)).collect();
                assert_eq!(prices.len(), 2, "both prices are offered after their source is analyzed");
                assert!(prices.iter().any(|action| action.payment_proven == Some(true)));
                assert!(prices.iter().any(|action| action.payment_proven == Some(false)));
                let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_ref() else { panic!() };
                let proven = ctx.payment_proven_actions.as_ref().unwrap();
                assert!(proven.iter().any(|action| matches!(action, LegalAction::CastSpell {
                    spell_id, casting_method, ..
                } if *spell_id == spell && !matches!(casting_method, ironsmith::alternative_cast::CastingMethod::Normal))),
                    "free or Warp payment is proven without waiting for normal cost");
                assert!(!proven.iter().any(|action| matches!(action, LegalAction::CastSpell {
                    spell_id, casting_method: ironsmith::alternative_cast::CastingMethod::Normal, ..
                } if *spell_id == spell)));
                assert!(!ctx.analysis_complete);
            }
        });
    }

    #[test]
    fn timing_candidates_are_clickable_without_funding_and_remain_timing_checked() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let alice = PlayerId::from_index(0);
            wasm.game.turn.active_player = alice;
            wasm.game.turn.phase = ironsmith::game_state::Phase::FirstMain;
            wasm.game.turn.step = None;
            let card = ironsmith::CardBuilder::new(ironsmith::ids::CardId::new(), "Unfunded sorcery")
                .card_types(vec![ironsmith::types::CardType::Sorcery])
                .mana_cost(ironsmith::mana::ManaCost::from_symbols(vec![ironsmith::ManaSymbol::Red])).build();
            let spell = wasm.game.create_object_from_card(&card, alice, ironsmith::Zone::Hand);
            wasm.pending_decision = Some(DecisionContext::Priority(ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap()));
            let deferred_view = DecisionView::from_context(&wasm.game, wasm.pending_decision.as_ref().unwrap(), alice, None, None);
            let DecisionView::Priority { actions: pending, analysis_complete, .. } = deferred_view else { panic!("expected priority"); };
            assert!(!analysis_complete);
            assert!(!pending.iter().any(|action| action.object_id == Some(spell.0)), "snapshot must not enumerate undiscovered candidates");
            assert!(wasm.begin_priority_analysis("unfunded".into()));
            let mut finished = false;
            for _ in 0..1000 {
                if wasm.advance_priority_analysis("unfunded", 8).unwrap() == Some(true) { finished = true; break; }
            }
            assert!(finished, "unfunded eligibility analysis must finish");
            let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.clone() else { panic!() };
            let view = DecisionView::from_context(&wasm.game, &DecisionContext::Priority(ctx.clone()), alice, None, None);
            let DecisionView::Priority { actions, .. } = view else { panic!("expected priority"); };
            let action = actions.iter().find(|action| action.object_id == Some(spell.0)).expect("unfunded sorcery must appear at main-phase timing");
            assert_eq!(action.payment_proven, Some(false));
            assert!(resolve_priority_action(&wasm.game, &ctx, None, Some(&action.action_ref)).unwrap().is_some());
            wasm.game.turn.active_player = PlayerId::from_index(1);
            assert!(resolve_priority_action(&wasm.game, &ctx, None, Some(&action.action_ref)).unwrap().is_none(), "off-turn sorcery must remain illegal");
        });
    }

    #[test]
    fn untapped_lands_offer_their_mana_abilities_whenever_the_player_has_priority() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let alice = PlayerId::from_index(0);
            wasm.game.turn.active_player = alice;
            // Upkeep: no spell is castable, so nothing would ever request mana.
            wasm.game.turn.phase = ironsmith::game_state::Phase::Beginning;
            wasm.game.turn.step = Some(ironsmith::game_state::Step::Upkeep);
            let card = ironsmith::CardBuilder::new(ironsmith::ids::CardId::new(), "Forest")
                .card_types(vec![ironsmith::types::CardType::Land])
                .subtypes(vec![ironsmith::types::Subtype::Forest]).build();
            let forest = wasm.game.create_object_from_card(&card, alice, ironsmith::Zone::Battlefield);
            wasm.pending_decision = Some(DecisionContext::Priority(ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap()));
            assert!(wasm.begin_priority_analysis("mana".into()));
            let mut finished = false;
            for _ in 0..1000 {
                if wasm.advance_priority_analysis("mana", 8).unwrap() == Some(true) { finished = true; break; }
            }
            assert!(finished);
            let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.clone() else { panic!() };
            assert!(ctx.actions.iter().any(|action| matches!(action,
                LegalAction::ActivateManaAbility { source, .. } if *source == forest)),
                "a player with priority may tap an untapped land for mana");
        });
    }

    #[test]
    fn new_hand_cards_show_pending_payment_before_their_search_starts() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let alice = PlayerId::from_index(0);
            wasm.game.turn.active_player = alice;
            wasm.game.turn.phase = ironsmith::game_state::Phase::FirstMain;
            wasm.game.turn.step = None;
            wasm.game.player_mut(alice).unwrap().mana_pool.red = 2;
            let card = ironsmith::CardBuilder::new(ironsmith::ids::CardId::new(), "New hand sorcery")
                .card_types(vec![ironsmith::types::CardType::Sorcery])
                .mana_cost(ironsmith::mana::ManaCost::from_symbols(vec![ironsmith::ManaSymbol::Red])).build();
            let first = wasm.game.create_object_from_card(&card, alice, ironsmith::Zone::Hand);
            let second = wasm.game.create_object_from_card(&card, alice, ironsmith::Zone::Hand);
            let payment_status = |wasm: &WasmGame, id: ObjectId| {
                let view = DecisionView::from_context(&wasm.game, wasm.pending_decision.as_ref().unwrap(), alice, None, None);
                let DecisionView::Priority { actions, .. } = view else { panic!("expected priority") };
                actions.iter().find(|action| action.object_id == Some(id.0)).map(|action| action.payment_proven)
            };
            assert!(wasm.priority_affordability_cache.is_empty());
            wasm.pending_decision = Some(DecisionContext::Priority(ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap()));
            wasm.refresh_priority_affordability_display().unwrap();
            assert_eq!(payment_status(&wasm, first), Some(Some(false)));
            assert_eq!(payment_status(&wasm, second), Some(Some(false)));
            assert!(wasm.begin_priority_analysis("new-hand".into()));
            assert_eq!(wasm.advance_priority_analysis("new-hand", 1).unwrap(), Some(false));
            assert_eq!(payment_status(&wasm, second), Some(Some(false)),
                "publishing another card's search must retain unvisited candidates");
            for _ in 0..1000 {
                if wasm.advance_priority_analysis("new-hand", 8).unwrap() == Some(true) { break; }
            }
            assert!(!wasm.priority_analysis_pending());
            assert_eq!(payment_status(&wasm, second), Some(Some(true)));
            wasm.game.turn.phase = ironsmith::game_state::Phase::Combat;
            wasm.pending_decision = Some(DecisionContext::Priority(ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap()));
            wasm.refresh_priority_affordability_display().unwrap();
            assert_eq!(payment_status(&wasm, second), None,
                "assuming mana must still enforce sorcery timing");
        });
    }

    #[test]
    fn affordability_cache_keeps_previous_mana_result_but_checks_timing_immediately() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let alice = PlayerId::from_index(0);
            wasm.game.turn.active_player = alice;
            wasm.game.turn.phase = ironsmith::game_state::Phase::FirstMain;
            wasm.game.turn.step = None;
            wasm.game.player_mut(alice).unwrap().mana_pool.red = 1;
            let card = ironsmith::CardBuilder::new(ironsmith::ids::CardId::new(), "Cached sorcery")
                .card_types(vec![ironsmith::types::CardType::Sorcery])
                .mana_cost(ironsmith::mana::ManaCost::from_symbols(vec![ironsmith::ManaSymbol::Red])).build();
            let spell = wasm.game.create_object_from_card(&card, alice, ironsmith::Zone::Hand);
            let has_spell = |wasm: &WasmGame| match &wasm.pending_decision {
                Some(DecisionContext::Priority(ctx)) => ctx.actions.iter().any(|action|
                    matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell)),
                _ => false,
            };
            wasm.pending_decision = Some(DecisionContext::Priority(ironsmith::game_loop::analyze_priority_context(&wasm.game, alice).unwrap()));
            wasm.refresh_priority_affordability_display().unwrap();
            assert!(has_spell(&wasm));
            // Timing must mask the cached positive even before any mana search.
            wasm.game.turn.phase = ironsmith::game_state::Phase::Combat;
            wasm.pending_decision = Some(DecisionContext::Priority(ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap()));
            wasm.refresh_priority_affordability_display().unwrap();
            assert!(!has_spell(&wasm));
            wasm.pending_decision = Some(DecisionContext::Priority(ironsmith::game_loop::analyze_priority_context(&wasm.game, alice).unwrap()));
            wasm.refresh_priority_affordability_display().unwrap();
            // Returning to main restores the old affordability while recomputing.
            wasm.game.turn.phase = ironsmith::game_state::Phase::NextMain;
            wasm.game.player_mut(alice).unwrap().mana_pool.red = 0;
            wasm.pending_decision = Some(DecisionContext::Priority(ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap()));
            wasm.refresh_priority_affordability_display().unwrap();
            assert!(has_spell(&wasm));
            let Some(DecisionContext::Priority(ctx)) = &wasm.pending_decision else { panic!() };
            let provisional_index = ctx.actions.iter().position(|action|
                matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell)).unwrap();
            let reference = priority_action_ref(&ctx.actions[provisional_index]);
            assert!(resolve_priority_action(&wasm.game, ctx, None, Some(&reference)).unwrap().is_some());
            assert!(resolve_priority_action(&wasm.game, ctx, Some(provisional_index), None).unwrap().is_some());
            assert!(!ironsmith::game_loop::analyze_priority_context(&wasm.game, alice).unwrap().actions.iter().any(|action|
                matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell)),
                "presentation assumption must never leak into authoritative affordability");
            assert!(wasm.begin_priority_analysis("cached".into()));
            for _ in 0..100 {
                if wasm.advance_priority_analysis("cached", 64).unwrap() == Some(true) { break; }
            }
            assert!(!wasm.priority_analysis_pending());
            assert!(!has_spell(&wasm), "completed negative must replace provisional positive");
            wasm.refresh_priority_affordability_display().unwrap();
            wasm.game.turn.phase = ironsmith::game_state::Phase::FirstMain;
            wasm.pending_decision = Some(DecisionContext::Priority(ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap()));
            wasm.refresh_priority_affordability_display().unwrap();
            assert!(!has_spell(&wasm), "cached negative stays unavailable during recheck");
        });
    }

    #[test]
    fn incomplete_priority_pass_does_not_search_unrelated_mana_sources() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut game, player, _, _) = crate::resource_payment_test_fixture();
            let spell = ironsmith::CardBuilder::new(ironsmith::CardId::new(), "Resource priority spell")
                .card_types(vec![ironsmith::types::CardType::Creature])
                .mana_cost(ironsmith::mana::ManaCost::from_symbols(vec![ManaSymbol::Green])).build();
            game.create_object_from_card(&spell, player, Zone::Hand);
            // Creation past max_created_tokens now creates what fits; the token
            // instruction-work budget remains a typed incomplete-execution limit.
            game.set_token_creation_limits(ironsmith::effects::tokens::TokenCreationLimits { max_instructions: 0, ..Default::default() });
            let mut context = ironsmith::decisions::context::PriorityContext::new(&game, player, vec![LegalAction::PassPriority]).unwrap();
            context.analysis_complete = false;
            let reference = priority_action_ref(&LegalAction::PassPriority);
            assert_eq!(resolve_priority_action(&game, &context, None, Some(&reference)).unwrap(), Some(LegalAction::PassPriority));
            assert_eq!(resolve_priority_action(&game, &context, Some(0), None).unwrap(), Some(LegalAction::PassPriority));
            assert!(ironsmith::decision::compute_actions_for_source(&game, player, None).is_err(), "fixture must exercise a failing mana search");
        });
    }

    #[test]
    fn resource_failed_priority_candidate_never_completes_as_unpayable() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let (mut game, player, source, _) = crate::resource_payment_test_fixture();
            let spell = ironsmith::CardBuilder::new(ironsmith::CardId::new(), "Resource priority spell")
                .card_types(vec![ironsmith::CardType::Creature])
                .mana_cost(ironsmith::mana::ManaCost::from_symbols(vec![ManaSymbol::Green])).build();
            let spell = game.create_object_from_card(&spell, player, Zone::Hand);
            // Creation past max_created_tokens now creates what fits; the token
            // instruction-work budget remains a typed incomplete-execution limit.
            game.set_token_creation_limits(ironsmith::effects::tokens::TokenCreationLimits { max_instructions: 0, ..Default::default() });
            wasm.game = game;
            let mut context = ironsmith::decisions::context::PriorityContext::new(&wasm.game, player, vec![LegalAction::PassPriority]).unwrap();
            context.analysis_complete = false;
            wasm.pending_decision = Some(DecisionContext::Priority(context));
            wasm.priority_analysis_job = Some(Box::new(PriorityAnalysisJob {
                token: "resource".into(), key: wasm.priority_analysis_key(), game: wasm.game.clone(), player,
                // An exact session: a menu-bound one never simulates the
                // activation whose resource failure this test surfaces.
                candidates: std::collections::VecDeque::from([PriorityCandidate { player, source: Some(spell), session: Default::default(), work_units: 0, presentation_checked: false }]),
                actions: vec![LegalAction::PassPriority],
                provisional_actions: Vec::new(),
                presentation_actions: Vec::new(),
                unresolved: false,
                unknown_actions: Vec::new(),
                role: PriorityShardRole::Whole,
            }));
            let mut failed = false;
            for _ in 0..256 {
                match wasm.advance_priority_analysis("resource", 1) {
                    Err(ironsmith::game_loop::GameLoopError::ExecutionFailed(ironsmith::effects::ExecutionError::ResourceLimitExceeded { .. })) => { failed = true; break; }
                    Ok(Some(false)) => {}
                    result => panic!("incomplete calculation misreported: {result:?}"),
                }
            }
            assert!(failed); assert!(wasm.priority_analysis_job.is_none());
            let Some(DecisionContext::Priority(context)) = wasm.pending_decision.as_ref() else { panic!() };
            assert!(!context.analysis_complete);
            assert_eq!(&*context.actions, &[LegalAction::PassPriority]);
            assert!(!wasm.game.is_tapped(source)); assert!(wasm.game.player(player).unwrap().hand.contains(&spell));
        });
    }

    #[test]
    fn priority_analysis_publishes_exact_menu_without_advancing_priority() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let alice = PlayerId::from_index(0);
            let expected =
                ironsmith::game_loop::analyze_priority_context(&wasm.game, alice).expect("fixture has complete replacement state").actions;
            assert!(wasm.begin_priority_analysis("one".into()));
            assert_eq!(wasm.advance_priority_analysis("one", 1).expect("fixture has complete replacement state"), Some(true));
            let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_ref() else {
                panic!("missing priority");
            };
            assert!(ctx.analysis_complete);
            assert_eq!(ctx.actions, expected);
            assert_eq!(wasm.game.turn.priority_player, Some(alice));
        });
    }
    #[test]
    fn land_plays_are_available_before_background_analysis_with_and_without_extra_plays() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            for unlimited in [false, true] {
                let (mut wasm, _restore) = fixture();
                let alice = PlayerId::from_index(0);
                let first = main_phase_with(&mut wasm, "First land", "Type: Land", ironsmith::Zone::Hand);
                let second = main_phase_with(&mut wasm, "Second land", "Type: Land", ironsmith::Zone::Hand);
                if unlimited {
                    main_phase_with(&mut wasm, "Land permission",
                        "Type: Enchantment\nYou may play any number of lands on each of your turns.",
                        ironsmith::Zone::Battlefield);
                }
                for (index, land) in [first, second].into_iter().enumerate() {
                    wasm.pending_decision = Some(DecisionContext::Priority(
                        ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap()));
                    wasm.refresh_priority_affordability_display().unwrap();
                    let action = LegalAction::PlayLand { land_id: land };
                    let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_ref() else { panic!() };
                    assert!(!ctx.analysis_complete);
                    let allowed = index == 0 || unlimited;
                    assert_eq!(ctx.actions.contains(&action), allowed);
                    assert_eq!(ctx.payment_proven_actions.as_ref().unwrap().contains(&action), allowed);
                    if allowed {
                        let resolved = resolve_priority_action(&wasm.game, ctx, None, Some(&priority_action_ref(&action))).unwrap();
                        assert_eq!(resolved, Some(action.clone()));
                        assert!(wasm.begin_priority_analysis("land-menu".into()));
                        wasm.advance_priority_analysis("land-menu", 1).unwrap();
                        let Some(DecisionContext::Priority(partial)) = wasm.pending_decision.as_ref() else { panic!() };
                        assert!(partial.payment_proven_actions.as_ref().unwrap().contains(&action));
                        if index == 0 {
                            assert!(partial.payment_proven_actions.as_ref().unwrap().contains(
                                &LegalAction::PlayLand { land_id: second }));
                        }
                        wasm.priority_analysis_job = None;
                        let mut dm = ironsmith::decision::AutoPassDecisionMaker;
                        let stable = wasm.game.object(land).unwrap().stable_id;
                        ironsmith::special_actions::perform(
                            ironsmith::special_actions::SpecialAction::PlayLand { card_id: land },
                            &mut wasm.game, alice, &mut dm).unwrap();
                        // CR 400.7: the land on the battlefield is a new object.
                        let played = wasm.game.find_object_by_stable_id(stable).unwrap();
                        assert_eq!(wasm.game.object(played).unwrap().zone, ironsmith::Zone::Battlefield);
                    }
                }
            }
        });
    }

    #[test]
    fn incremental_land_precedes_warp_and_final_actions_match_full_enumeration() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            let alice = PlayerId::from_index(0);
            wasm.game.turn.active_player = alice;
            wasm.game.turn.phase = ironsmith::game_state::Phase::FirstMain;
            wasm.game.turn.step = None;
            wasm.game.player_mut(alice).unwrap().mana_pool.red = 3;
            let card = ironsmith::CardBuilder::new(ironsmith::ids::CardId::new(), "Warp probe")
                .card_types(vec![ironsmith::types::CardType::Creature])
                .mana_cost(ironsmith::mana::ManaCost::from_symbols(vec![ironsmith::ManaSymbol::Generic(5)]))
                .build();
            let mut def = ironsmith::cards::CardDefinition::new(card);
            def.alternative_casts.push(ironsmith::alternative_cast::AlternativeCastingMethod::Warp {
                descriptive: false,
                cost: ironsmith::mana::ManaCost::from_symbols(vec![ironsmith::ManaSymbol::Generic(2), ironsmith::ManaSymbol::Red]),
                additional_cost: ironsmith::cost::TotalCost::free(),
            });
            let spell = wasm.game.create_object_from_definition(&def, alice, ironsmith::Zone::Hand);
            let land_card = ironsmith::CardBuilder::new(ironsmith::ids::CardId::new(), "Land probe")
                .card_types(vec![ironsmith::types::CardType::Land]).build();
            let land = wasm.game.create_object_from_card(&land_card, alice, ironsmith::Zone::Hand);
            let bob = PlayerId::from_index(1);
            let foreign_graveyard_land = wasm.game.create_object_from_card(&land_card, bob, ironsmith::Zone::Graveyard);
            let foreign_sideboard_land = wasm.game.create_object_from_card(&land_card, bob, ironsmith::Zone::OutsideGame);
            let sources = ironsmith::decision::priority_analysis_sources(&wasm.game, alice);
            assert!(sources.contains(&foreign_graveyard_land));
            assert!(sources.contains(&foreign_sideboard_land));
            // Exercise candidate coverage outside hand, including top library.
            for zone in [ironsmith::Zone::Battlefield, ironsmith::Zone::Graveyard, ironsmith::Zone::Exile, ironsmith::Zone::Library, ironsmith::Zone::Command] {
                wasm.game.create_object_from_definition(&def, alice, zone);
            }
            wasm.pending_decision = Some(DecisionContext::Priority(
                ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap()));
            let expected = ironsmith::game_loop::analyze_priority_context(&wasm.game, alice).unwrap().actions;
            assert!(expected.iter().any(|a| matches!(a, LegalAction::CastSpell { spell_id, casting_method: ironsmith::alternative_cast::CastingMethod::Alternative(0), .. } if *spell_id == spell)));
            assert!(wasm.begin_priority_analysis("progress".into()));
            assert_eq!(wasm.advance_priority_analysis("progress", 1).unwrap(), Some(false));
            let Some(DecisionContext::Priority(first)) = &wasm.pending_decision else { panic!() };
            assert!(first.actions.contains(&LegalAction::PlayLand { land_id: land }));
            assert!(!first.analysis_complete);
            assert!(!first.actions.iter().any(|a| matches!(a, LegalAction::CastSpell { .. })));
            let mut previous = first.actions.clone();
            for _ in 0..1000 {
                let done = wasm.advance_priority_analysis("progress", 8).unwrap() == Some(true);
                let Some(DecisionContext::Priority(ctx)) = &wasm.pending_decision else { panic!() };
                assert!(previous.iter().all(|action| ctx.actions.contains(action)));
                previous = ctx.actions.clone();
                if done {
                    assert!(ctx.analysis_complete);
                    assert_eq!(ctx.actions.len(), expected.len());
                    assert!(expected.iter().all(|action| ctx.actions.contains(action)));
                    return;
                }
            }
            panic!("analysis did not finish");
        });
    }
    #[test]
    fn keyword_payment_analysis_obeys_budget_and_never_hides_a_payable_spell() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            for amount in [2, 3] {
                let (mut wasm, _restore) = fixture();
                let alice = PlayerId::from_index(0);
                wasm.game.turn.active_player = alice;
                wasm.game.turn.phase = ironsmith::game_state::Phase::FirstMain;
                wasm.game.turn.step = None;
                let source = ironsmith::cards::builders::CardDefinitionBuilder::new(ironsmith::ids::CardId::new(), "Life-cost source")
                    .card_types(vec![ironsmith::types::CardType::Land])
                    .with_ability(ironsmith::Ability::mana_with_effects(
                        ironsmith::cost::TotalCost::from_cost(ironsmith::costs::Cost::life(1)),
                        vec![ironsmith::effect::Effect::add_mana_of_any_color_restricted(1,
                            vec![ironsmith::color::Color::White, ironsmith::color::Color::Blue])])).build();
                for _ in 0..2 { wasm.game.create_object_from_definition(&source, alice, ironsmith::Zone::Battlefield); }
                let definition = ironsmith::cards::builders::CardDefinitionBuilder::new(ironsmith::ids::CardId::new(), "Improvise slice probe")
                    .card_types(vec![ironsmith::types::CardType::Artifact])
                    .mana_cost(ironsmith::mana::ManaCost::from_pips(vec![vec![ironsmith::ManaSymbol::Blue]; amount]))
                    .with_ability(ironsmith::Ability::static_ability(ironsmith::static_abilities::StaticAbility::improvise()))
                    .build();
                let spell = wasm.game.create_object_from_definition(&definition, alice, ironsmith::Zone::Hand);
                wasm.pending_decision = Some(DecisionContext::Priority(
                    ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap()));
                let expected = ironsmith::game_loop::analyze_priority_context(&wasm.game, alice).unwrap().actions;
                assert_eq!(expected.iter().any(|action| matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell)), amount == 2);
                assert!(wasm.begin_priority_analysis("keyword".into()));
                assert_eq!(wasm.advance_priority_analysis("keyword", 1).unwrap(), Some(false));
                let retained = wasm.priority_analysis_job.as_ref().unwrap().candidates.iter().any(|candidate| candidate.source == Some(spell));
                let Some(DecisionContext::Priority(first)) = &wasm.pending_decision else { panic!() };
                let first_has_spell = first.actions.iter().any(|action| matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell));
                // The menu is an upper bound on what can be paid (payment is
                // validated on announcement): it may offer a spell the exact
                // planner refuses, never the reverse.
                assert!(retained || first_has_spell || amount != 2,
                    "a payable spell is never published as unavailable");
                assert!(wasm.last_analysis_slice_nodes <= 1);
                let mut completed = false;
                for _ in 0..1000 {
                    let done = wasm.advance_priority_analysis("keyword", 1).unwrap() == Some(true);
                    assert!(wasm.last_analysis_slice_nodes <= 1);
                    if done { completed = true; break; }
                }
                assert!(completed);
                let Some(DecisionContext::Priority(ctx)) = &wasm.pending_decision else { panic!() };
                assert!(ctx.analysis_complete);
                assert!(expected.iter().all(|action| ctx.actions.contains(action)));
                assert_eq!(wasm.game.player(alice).unwrap().life, 20);
            }
        });
    }
    #[test]
    fn priority_analysis_rejects_mutation_perspective_and_cancelled_jobs() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            assert!(wasm.begin_priority_analysis("one".into()));
            wasm.game.player_mut(PlayerId::from_index(0)).unwrap().life -= 1;
            assert_eq!(wasm.advance_priority_analysis("one", 128).expect("fixture has complete replacement state"), None);
            assert!(wasm.begin_priority_analysis("two".into()));
            wasm.perspective = PlayerId::from_index(1);
            assert_eq!(wasm.advance_priority_analysis("two", 128).expect("fixture has complete replacement state"), None);
            assert!(wasm.begin_priority_analysis("three".into()));
            wasm.cancel_priority_analysis();
            assert_eq!(wasm.advance_priority_analysis("three", 128).expect("fixture has complete replacement state"), None);
        });
    }

    /// A board whose candidates differ: affordable and unaffordable spells, a
    /// land play, a mana source and an activation that taps for its cost.
    fn sharding_board(wasm: &mut WasmGame) {
        use ironsmith::Zone::{Battlefield, Hand};
        for index in 0..3 {
            main_phase_with(wasm, &format!("Red source {index}"), "Type: Artifact\n{T}: Add {R}.", Battlefield);
        }
        for index in 0..5 {
            main_phase_with(wasm, &format!("Cheap sorcery {index}"), "Mana cost: {R}\nType: Sorcery\nYou gain 1 life.", Hand);
        }
        main_phase_with(wasm, "Dear sorcery", "Mana cost: {5}{R}\nType: Sorcery\nYou gain 1 life.", Hand);
        main_phase_with(wasm, "Green land", "Type: Land\n{T}: Add {G}.", Hand);
        main_phase_with(wasm, "Tapping draw stone", "Mana cost: {2}\nType: Artifact\n{2}, {T}: Draw a card.", Battlefield);
        main_phase_with(wasm, "Dear draw stone", "Mana cost: {2}\nType: Artifact\n{7}, {T}: Draw a card.", Battlefield);
    }

    /// The published menu as order-free text, so two analyses can be compared.
    fn published_menu(wasm: &WasmGame) -> (Vec<String>, Vec<String>, Vec<String>, bool, bool) {
        let Some(DecisionContext::Priority(ctx)) = wasm.pending_decision.as_ref() else { panic!("no priority menu") };
        let sorted = |actions: &[LegalAction]| {
            let mut text: Vec<_> = actions.iter().map(|action| format!("{action:?}")).collect();
            text.sort();
            text
        };
        (sorted(&ctx.actions.to_vec()), sorted(ctx.payment_proven_actions.as_deref().unwrap_or_default()),
            sorted(&ctx.presentation_actions), ctx.payment_unresolved, ctx.analysis_complete)
    }

    fn seed_priority_menu(wasm: &mut WasmGame) {
        let alice = PlayerId::from_index(0);
        wasm.priority_analysis_job = None;
        wasm.priority_affordability_cache.clear();
        wasm.priority_affordability_seed_key = None;
        wasm.priority_affordability_completed_key = None;
        wasm.pending_decision = Some(DecisionContext::Priority(
            ironsmith::game_loop::priority_context(&wasm.game, alice).unwrap(),
        ));
        wasm.refresh_priority_presentation_unless_automating().unwrap();
    }

    /// Every helper shard's reports, as the JSON the lead absorbs.
    fn helper_reports(wasm: &mut WasmGame, shards: usize) -> Vec<String> {
        let mut reports = Vec::new();
        for shard in 1..shards {
            assert!(wasm.begin_priority_analysis_shard("sharded".into(), shard, shards));
            loop {
                let step = wasm.advance_priority_analysis_step("sharded", 64).unwrap().expect("helper job is current");
                assert!(!step.published, "a helper never publishes a menu");
                reports.extend(step.report.map(|report| serde_json::to_string(&report).unwrap()));
                if step.finished { break; }
            }
        }
        reports
    }

    fn run_lead(wasm: &mut WasmGame, shards: usize, reports: &[String]) {
        assert!(wasm.begin_priority_analysis_shard("sharded".into(), 0, shards));
        let mut finished = false;
        let mut reports = reports.iter();
        while !finished {
            let step = if wasm.priority_analysis_awaiting_shards() {
                let report = reports.next().expect("the lead waits only while reports are owed");
                wasm.absorb_priority_analysis_shard("sharded", report).unwrap()
            } else {
                wasm.advance_priority_analysis_step("sharded", 64).unwrap()
            };
            finished = step.expect("lead job is current").finished;
        }
        assert!(wasm.priority_analysis_job.is_none());
    }

    #[test]
    fn sharded_analysis_publishes_the_menu_one_replica_would() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            sharding_board(&mut wasm);
            wasm.game.player_mut(PlayerId::from_index(0)).unwrap().mana_pool.red = 1;
            seed_priority_menu(&mut wasm);
            let seeded = wasm.pending_decision.clone();
            assert!(wasm.begin_priority_analysis("whole".into()));
            while wasm.advance_priority_analysis("whole", 64).unwrap() == Some(false) {}
            let whole = published_menu(&wasm);
            assert!(whole.4, "the single replica finishes");
            assert!(whole.1.iter().any(|action| action.contains("CastSpell")), "proven: {:?}", whole.1);
            assert!(whole.0.len() < whole.2.len(), "some offers are unaffordable");
            for shards in [2, 3, 5, 40] {
                wasm.pending_decision = seeded.clone();
                let reports = helper_reports(&mut wasm, shards);
                assert_eq!(published_menu(&wasm).4, false, "helpers leave the pending menu alone");
                if shards <= 5 {
                    assert!(reports.iter().any(|report| report.contains("cast_spell")),
                        "{shards} shards never sent a proven spell: {reports:?}");
                }
                run_lead(&mut wasm, shards, &reports);
                assert_eq!(published_menu(&wasm), whole, "{shards} shards");
            }
        });
    }

    #[test]
    fn a_report_the_lead_cannot_resolve_is_analysed_by_the_lead_instead() {
        with_fixture_stack(|| {
            let _ids = crate::test_id_counter_guard();
            let (mut wasm, _restore) = fixture();
            sharding_board(&mut wasm);
            wasm.game.player_mut(PlayerId::from_index(0)).unwrap().mana_pool.red = 1;
            seed_priority_menu(&mut wasm);
            let seeded = wasm.pending_decision.clone();
            assert!(wasm.begin_priority_analysis("whole".into()));
            while wasm.advance_priority_analysis("whole", 64).unwrap() == Some(false) {}
            let whole = published_menu(&wasm);
            wasm.pending_decision = seeded;
            // The helper claims its sources settled, naming an action this
            // replica does not have. Dropping it would retire real offers.
            let reports: Vec<_> = helper_reports(&mut wasm, 2).into_iter().map(|report| {
                let mut report: PriorityShardReport = serde_json::from_str(&report).unwrap();
                for (source, reference) in report.proven.drain(..).collect::<Vec<_>>() {
                    let unknown = match (source, reference) {
                        (Some(source), PriorityActionRef::CastSpell { .. }) =>
                            PriorityActionRef::ActivateAbility { source, ability_index: 99 },
                        (_, reference) => reference,
                    };
                    report.proven.push((source, unknown));
                }
                serde_json::to_string(&report).unwrap()
            }).collect();
            assert!(reports.iter().any(|report| report.contains("99")));
            run_lead(&mut wasm, 2, &reports);
            assert_eq!(published_menu(&wasm), whole);
        });
    }
}

impl WasmGame {
    fn inspector_actions_with(
        &self,
        object_id: u64,
        requested_ability: Option<usize>,
        planner: &mut impl FnMut(&ironsmith::mana_payment::ManaPaymentRequest) -> Option<bool>,
    ) -> Result<JsValue, JsValue> {
        let checked = self.game.continuous_query_snapshot().map_err(|error|
            JsValue::from_str(&format!("inspector action analysis failed: {error}")))?;
        let mut actions = Vec::new();
        if let Some(DecisionContext::Priority(priority)) = self.pending_decision.as_ref() {
            let mut candidates = Vec::new();
            for actor in self.game.priority_team_players() {
                candidates.extend(ironsmith::decision::compute_actions_assuming_mana_for_presentation(
                    &checked, actor, Some(ObjectId::from_raw(object_id)),
                ).map_err(|error| JsValue::from_str(&format!("inspector timing analysis failed: {error}")))?);
            }
            for (index, action) in candidates.iter().enumerate() {
                let (LegalAction::ActivateAbility {
                    source,
                    ability_index,
                }
                | LegalAction::ActivateManaAbility {
                    source,
                    ability_index,
                }) = action
                else {
                    continue;
                };
                if source.0 != object_id
                    || requested_ability.is_some_and(|index| index != *ability_index)
                {
                    continue;
                }
                let mut view = build_action_view(
                    &checked,
                    self.perspective,
                    self.active_viewed_cards.as_ref(),
                    index,
                    action,
                    None,
                );
                if view.object_id.is_some() {
                    view.mana_payment_available = activation_mana_payment_available(
                        &checked,
                        priority.player,
                        action,
                        planner,
                    );
                    actions.push(view);
                }
            }
        }
        serde_wasm_bindgen::to_value(&actions)
            .map_err(|e| JsValue::from_str(&format!("inspectorActions encode failed: {e}")))
    }
}

pub(super) struct InspectorAnalysisJob {
    token: String,
    key: SnapshotCacheKey,
    object_id: u64,
    ability: Option<usize>,
    counters: ironsmith::ids::IdCountersSnapshot,
}

#[wasm_bindgen]
impl WasmGame {
    #[wasm_bindgen(js_name = beginInspectorAnalysis)]
    pub fn begin_inspector_analysis(
        &mut self,
        token: String,
        object_id: u64,
        ability: Option<usize>,
    ) {
        self.inspector_analysis_job = Some(Box::new(InspectorAnalysisJob {
            token,
            key: self.priority_analysis_key(),
            object_id,
            ability,
            counters: snapshot_id_counters(),
        }));
    }
    #[wasm_bindgen(js_name = stepInspectorAnalysis)]
    pub fn step_inspector_analysis(
        &mut self,
        token: String,
        _budget: usize,
    ) -> Result<JsValue, JsValue> {
        let Some(mut job) = self.inspector_analysis_job.take() else {
            return Ok(JsValue::FALSE);
        };
        if job.token != token || job.key != self.priority_analysis_key() {
            return Ok(JsValue::FALSE);
        }
        let counters = snapshot_id_counters();
        restore_id_counters(job.counters);
        // The inspector greys out what certainly cannot be paid, like the
        // priority menu. Proving an awkward cost unpayable exactly (a five
        // colour cost beside a mana trigger) has no bound, and the panel would
        // spin on it for as long as it stayed open.
        let result = self.inspector_actions_with(job.object_id, job.ability, &mut |request| {
            Some(ironsmith::mana_payment::payment_may_be_possible(&self.game, request))
        });
        job.counters = snapshot_id_counters();
        restore_id_counters(counters);
        self.last_analysis_slice_nodes = 0;
        result
    }
}

// Optional payment ranking never mutates a game. The result is a constrained
// replan command, sent through the normal authoritative multiplayer path.
pub(super) struct PaymentAnalysisJob {
    token: String,
    key: SnapshotCacheKey,
    analysis: ironsmith::mana_payment::ManaPaymentAnalysis,
    request: ironsmith::mana_payment::ManaPaymentRequest,
    score: ironsmith::mana_payment::ManaPaymentScore,
    payable: bool,
    /// Search units spent so far on this optional ranking.
    units: usize,
}

/// Search units an optional ranking may spend improving a proposal that can
/// already be paid. Ranking only ever replaces the proposal at its very end,
/// so a long search shows "Improving" for its whole run and usually changes
/// nothing. An unfunded proposal is never cut off: the search is then the
/// only way the prompt gets a payable plan without manual taps.
const PAYABLE_RANKING_WORK_CAP: usize = 256;

#[wasm_bindgen]
impl WasmGame {
    #[wasm_bindgen(js_name = beginPaymentAnalysis)]
    pub fn begin_payment_analysis(&mut self, token: String) -> bool {
        let Some(DecisionContext::ManaPayment(ctx)) = self.pending_decision.as_ref() else {
            return false;
        };
        self.payment_analysis_job = Some(Box::new(PaymentAnalysisJob {
            token,
            key: self.priority_analysis_key(),
            analysis: ironsmith::mana_payment::ManaPaymentAnalysis::ranked(
                &self.game,
                ctx.request.clone(),
            ),
            request: ctx.request.clone(),
            score: ctx.plan.score,
            payable: ctx.plan.payable,
            units: 0,
        }));
        true
    }

    #[wasm_bindgen(js_name = cancelPaymentAnalysis)]
    pub fn cancel_payment_analysis(&mut self) {
        self.payment_analysis_job = None;
    }

    #[wasm_bindgen(js_name = stepPaymentAnalysis)]
    pub fn step_payment_analysis(
        &mut self,
        token: String,
        budget: usize,
    ) -> Result<JsValue, JsValue> {
        use ironsmith::mana_payment::{
            ManaPaymentSourceKind, PlannedPipPayment, RequiredAlternativePayment,
            RequiredManaActivation,
        };
        let Some(mut job) = self.payment_analysis_job.take() else {
            return Ok(JsValue::FALSE);
        };
        if job.token != token || job.key != self.priority_analysis_key() {
            return Ok(JsValue::FALSE);
        }
        let counters = snapshot_id_counters();
        let result = job.analysis.step(budget.clamp(1, 8));
        restore_id_counters(counters);
        job.units = job.units.saturating_add(job.analysis.last_slice_units().max(1));
        let Some(result) = result else {
            if job.payable && job.units >= PAYABLE_RANKING_WORK_CAP {
                // Keep the proposal the prompt already shows.
                return Ok(JsValue::FALSE);
            }
            self.payment_analysis_job = Some(job);
            return Ok(JsValue::NULL);
        };
        let Ok(plan) = result else {
            return Ok(JsValue::FALSE);
        };
        if job.payable && plan.score >= job.score {
            return Ok(JsValue::FALSE);
        }
        let mut preferences = job.request.preferences;
        preferences.required_activations = plan
            .mana_ability_steps
            .iter()
            .map(|step| RequiredManaActivation {
                source: step.source,
                ability_index: step.ability_index,
                color_restriction: step.color_restriction.clone(),
            })
            .collect();
        preferences.required_alternatives = plan
            .allocations
            .iter()
            .filter_map(|allocation| {
                let (source, kind) = match allocation.payment {
                    PlannedPipPayment::Convoke(source) => (source, ManaPaymentSourceKind::Convoke),
                    PlannedPipPayment::Improvise(source) => {
                        (source, ManaPaymentSourceKind::Improvise)
                    }
                    PlannedPipPayment::Delve(source) => (source, ManaPaymentSourceKind::Delve),
                    PlannedPipPayment::Waterbend(source) => (source, ManaPaymentSourceKind::Waterbend),
                    _ => return None,
                };
                Some(RequiredAlternativePayment { source, kind })
            })
            .collect();
        let command = UiCommand::ManaPayment {
            response: mana_payment_replan_command(preferences),
        };
        serde_wasm_bindgen::to_value(&command)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }
}
