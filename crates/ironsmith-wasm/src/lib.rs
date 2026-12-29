#![expect(
    clippy::too_many_arguments,
    reason = "snapshot and JS choice boundaries carry explicit perspective, visibility, identity, and cache state"
)]
#![expect(
    clippy::type_complexity,
    reason = "WASM session and cryptographic setup state retain their typed components across suspension boundaries"
)]

//! WASM-facing API for browser integration.
//!
//! This module provides a small wrapper around `GameState` so JavaScript can:
//! - create/reset a game
//! - mutate a bit of state
//! - read a serializable snapshot

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use rand::SeedableRng;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use ironsmith::cards::{CardDefinition, CardRegistry};
use ironsmith::color::{Color, ColorSet};
use ironsmith::combat_state::AttackTarget;
use ironsmith::decision::{
    AttackerDeclaration, BlockerDeclaration, DecisionMaker, GameProgress, GameResult, LegalAction,
};
use ironsmith::decisions::context::{
    DecisionContext, DecisionHiddenCardVisibility, SelectionIdentity, SelectionRevealPolicy,
    ViewCardsContext,
};
use ironsmith::game_loop::{
    ActivationStage, CastStage, PendingPriorityContinuation, PriorityActionPerfMetrics,
    PriorityAdvancePerfMetrics, PriorityLoopState, PriorityResponse, advance_priority_with_dm,
    apply_decision_context_with_dm, apply_priority_response_with_dm,
    last_priority_action_perf, last_priority_advance_perf,
};
use ironsmith::game_state::{GameState, HiddenInfoOperation, StackEntry, Target};
use ironsmith::ids::{
    CardId, ObjectId, PlayerId, StableId, restore_id_counters, snapshot_id_counters,
};
use ironsmith::mana::{ManaCost, ManaSymbol};
use ironsmith::static_abilities::StaticAbilityId;
use ironsmith::targeting::{normalize_targets_for_requirements, validate_flat_target_assignment};
use ironsmith::triggers::TriggerQueue;
use ironsmith::types::{CardType, Supertype};
use ironsmith::zone::Zone;
use ironsmith_compiled_artifact::CompiledCardArtifact;

mod stack_snapshots;
use stack_snapshots::{
    StackObjectSnapshot, build_stack_object_snapshot, deterministic_match_seed,
    insert_pending_stack_object_snapshots, pending_stack_preview_id,
};

mod bounded_cache;
mod embedded_card_catalog;
mod ui_snapshot;
mod type_labels;
#[cfg(target_arch = "wasm32")]
use ui_snapshot::SnapshotJsEncodingCache;
use ui_snapshot::{
    PlayerStickerSheetsView,
    GameSnapshot, SnapshotObjectViewCache, battlefield_transition_snapshots,
    build_object_details_snapshot,
};

#[cfg(test)]
static TEST_ID_COUNTER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
fn compile_test_card_definitions(
    query: &str,
) -> Result<Vec<ironsmith::cards::CardDefinition>, String> {
    let path = ironsmith_tools::default_cards_path();
    let payloads = ironsmith_tools::load_card_payloads_by_name(
        path.to_str()
            .ok_or_else(|| format!("catalog path is not valid UTF-8: {}", path.display()))?,
        query,
    )
    .map_err(|error| format!("failed to load {query:?} from the test catalog: {error}"))?;
    if payloads.is_empty() {
        return Err(format!("unknown card name: {query}"));
    }
    payloads
        .iter()
        .map(ironsmith_tools::compile_runtime_definition_from_payload)
        .collect()
}

#[cfg(test)]
pub(crate) fn test_id_counter_guard() -> std::sync::MutexGuard<'static, ()> {
    TEST_ID_COUNTER_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct PerfTimer {
    #[cfg(target_arch = "wasm32")]
    started_at_ms: f64,
    #[cfg(not(target_arch = "wasm32"))]
    started_at: Instant,
}

impl PerfTimer {
    fn start() -> Self {
        Self {
            #[cfg(target_arch = "wasm32")]
            started_at_ms: js_sys::Date::now(),
            #[cfg(not(target_arch = "wasm32"))]
            started_at: Instant::now(),
        }
    }

    fn elapsed_ms(&self) -> f64 {
        #[cfg(target_arch = "wasm32")]
        {
            js_sys::Date::now() - self.started_at_ms
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            self.started_at.elapsed().as_secs_f64() * 1000.0
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct SnapshotPerfMetrics {
    snapshot_id: u64,
    battlefield_transition_ms: f64,
    snapshot_build_ms: f64,
    pending_stack_insert_ms: f64,
    snapshot_encode_ms: f64,
    total_snapshot_ms: f64,
    player_count: usize,
    battlefield_size: usize,
    stack_size: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SnapshotCacheKey {
    mutation_revision: u64,
    state_shape_hash: u64,
    zone_revision: u64,
    perspective: PlayerId,
    pending_decision_hash: u64,
    mana_payment_hash: u64,
    game_over_hash: u64,
    pending_cast_stack_id: Option<ObjectId>,
    active_resolving_stack_hash: u64,
    active_viewed_cards_hash: u64,
    crypto_requirements_hash: u64,
    static_library_top_visibility_hash: u64,
    cancelable: bool,
    undo_land_stable_id: Option<u64>,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
struct CachedSnapshot {
    key: SnapshotCacheKey,
    value: JsValue,
    perf: SnapshotPerfMetrics,
}

#[derive(Debug, Clone)]
struct ManabrewDistributionState {
    description: String,
    target_names: Vec<String>,
    target_index: usize,
    remaining: u32,
    min_per_target: u32,
    allocations: Vec<u32>,
}

#[derive(Debug, Clone)]
struct ManabrewCounterState {
    target_name: String,
    counter_names: Vec<String>,
    available: Vec<u32>,
    counter_index: usize,
    remaining: u64,
    minimum_remaining: u64,
    allocations: Vec<u32>,
}

#[derive(Debug, Clone)]
struct ManabrewTargetState {
    requirements: Vec<ironsmith::decisions::context::TargetRequirementContext>,
    selections: Vec<Vec<Target>>,
    additional_remaining: usize,
    context: String,
    cancellable: bool,
}

#[derive(Debug, Clone)]
struct ManabrewOpaqueExileBinding {
    action_ref: PriorityActionRef,
    /// Paired public identity captured with the menu, never reconstructed from its index.
    hidden_identity: Option<(u8, u16, String)>,
}

#[derive(Debug, Clone)]
enum ManabrewPromptBinding {
    Priority {
        actions: HashMap<String, usize>,
        opaque_exile: HashMap<usize, ManabrewOpaqueExileBinding>,
        pass_index: usize,
    },
    PregameChoices { actions: Vec<PriorityActionRef> },
    Mulligan {
        keep_index: usize,
        mulligan_index: usize,
    },
    Boolean,
    Number { minimum_remaining:u32, maximum_remaining:u32, accumulated:u32, description:String },
    TextNameGroups {
        description: String,
        groups: Vec<Vec<String>>,
    },
    TextNames {
        names: Vec<String>,
    },
    Options {
        indices: Vec<usize>,
    },
    DistributionNumber {
        state: ManabrewDistributionState,
    },
    CombatDamage {
        targets: Vec<String>,
    },
    DistributionOptions {
        state: ManabrewDistributionState,
        amounts: Vec<u32>,
    },
    CounterNumber {
        state: ManabrewCounterState,
    },
    Objects {
        objects: HashMap<String, ObjectId>,
    },
    Targets {
        targets: HashMap<String, Target>,
        state: ManabrewTargetState,
    },
    Attackers {
        attackers: HashMap<String, ObjectId>,
        targets: HashMap<String, AttackTarget>,
    },
    Blockers {
        objects: HashMap<String, ObjectId>,
    },
    Reorder {
        indices: HashMap<String, usize>,
    },
    Colors {
        indices: HashMap<String, usize>,
    },
    Partition {
        objects: HashMap<String, ObjectId>,
        secondary_zone_index: usize,
    },
    AuthoritativePayment {
        plan_id: String,
        request_hash: String,
        actions: HashMap<String, ManaPaymentCommand>,
        can_confirm_manually: bool,
        /// Whether the engine found any way to pay under the current choices.
        payable: bool,
    },
}

#[derive(Debug, Clone)]
struct ManabrewOpenPrompt {
    prompt_id: u32,
    deciding_player: PlayerId,
    decision_hash: u64,
    source_card_id: Option<String>,
    source_card: Option<manabrew_protocol::game::CardDto>,
    input: manabrew_protocol::prompts::PromptInput,
    binding: ManabrewPromptBinding,
}

/// A Manabrew seat's standing "pass until this player's step" answer. The
/// adapter keeps passing priority for the seat until the step arrives, across
/// turn boundaries, the way Manabrew's hosted Forge engine holds it.
#[derive(Debug, Clone)]
struct ManabrewHold {
    player: PlayerId,
    step: u8,
    through_combat: bool,
    declared_turn: u32,
    observed_turn: u32,
    max_step: u8,
}

fn hash_debug_value(value: &impl std::fmt::Debug) -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{value:?}").hash(&mut hasher);
    hasher.finish()
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct ReplayExecutionPerfMetrics {
    root_kind: String,
    restore_checkpoint_ms: f64,
    root_execution_ms: f64,
    decision_maker_finish_ms: f64,
    total_ms: f64,
    outcome_kind: String,
    progress_kind: Option<String>,
    priority_action: Option<PriorityActionPerfMetrics>,
    priority_advance: Option<PriorityAdvancePerfMetrics>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct AdvanceUntilDecisionPerfMetrics {
    total_ms: f64,
    iterations: usize,
    pregame_normalize_ms: f64,
    pregame_decision_build_ms: f64,
    runner_advance_ms: f64,
    auto_cleanup_discard_ms: f64,
    replay_advance_ms: f64,
    final_outcome: String,
    replay_execution: Option<ReplayExecutionPerfMetrics>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct DispatchPerfMetrics {
    command_kind: String,
    pending_decision_kind: String,
    route_kind: String,
    command_decode_ms: f64,
    command_to_response_ms: f64,
    checkpoint_capture_ms: f64,
    execute_with_replay_ms: f64,
    apply_progress_ms: f64,
    total_dispatch_ms: f64,
    outcome_kind: String,
    replay_execution: Option<ReplayExecutionPerfMetrics>,
    advance_until_decision: Option<AdvanceUntilDecisionPerfMetrics>,
    /// Every advance this dispatch ran, in order, so the reported total can be
    /// reconciled against the caller's measured wasm time.
    advance_until_decision_calls: Vec<AdvanceUntilDecisionPerfMetrics>,
    snapshot: Option<SnapshotPerfMetrics>,
}

/// Largest pool amount JS numbers represent exactly (2^53 - 1); mana counts
/// cross the wasm boundary saturated at it (serde-wasm-bindgen rejects larger
/// u64 values).
pub(crate) const MAX_JS_SAFE_MANA: u64 = (1 << 53) - 1;

#[derive(Debug, Clone, Serialize)]
struct ManaPoolView {
    white: u64,
    blue: u64,
    black: u64,
    red: u64,
    green: u64,
    colorless: u64,
}

impl From<&ironsmith::player::ManaPool> for ManaPoolView {
    fn from(pool: &ironsmith::player::ManaPool) -> Self {
        Self {
            white: pool.white.min(MAX_JS_SAFE_MANA),
            blue: pool.blue.min(MAX_JS_SAFE_MANA),
            black: pool.black.min(MAX_JS_SAFE_MANA),
            red: pool.red.min(MAX_JS_SAFE_MANA),
            green: pool.green.min(MAX_JS_SAFE_MANA),
            colorless: pool.colorless.min(MAX_JS_SAFE_MANA),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct PlannedManaSourceView {
    source_id: String,
    source_name: String,
    payment_kind: String,
    ability_index: usize,
    color_restriction: Vec<String>,
    expected_mana: ManaPoolView,
    undo_safe: bool,
    required: bool,
    preserved: bool,
}

#[derive(Debug, Clone, Serialize)]
struct PlannedPipAllocationView {
    pip_id: u32,
    printed_index: usize,
    payment_kind: String,
    source_id: Option<String>,
    symbol: Option<String>,
    life: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
struct AvailableManaSourceView {
    source_id: String,
    source_name: String,
    payment_kinds: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ManaPaymentEditorView {
    payment_pips: Vec<Vec<String>>,
    transaction_id: String,
    fixed_excluded_source_ids: Vec<String>,
    fixed_activation_excluded_source_ids: Vec<String>,
    required_activations: Vec<ManaPaymentActivationCommand>,
    required_alternatives: Vec<ManaPaymentAlternativeCommand>,
    required_life_pips: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    x_allocation: Option<[u32; 5]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    planned_x_allocation: Option<[u32; 5]>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    x_spending_rules: Vec<String>,
    activation_options: Vec<ManaActivationOptionView>,
    activation_options_complete: bool,
    life_options: Vec<ManaLifeOptionView>,
    reserved_sources: Vec<ReservedPaymentSourceView>,
}

#[derive(Serialize)]
struct ManaPaymentOptionsView {
    activation_options: Vec<ManaActivationOptionView>,
    mana_abilities: Vec<ManualManaAbilityView>,
}

#[derive(Debug, Clone, Serialize)]
struct ManaActivationOptionView {
    source_id: String,
    source_name: String,
    ability_index: usize,
    color_restriction: Option<Vec<String>>,
    expected_mana: ManaPoolView,
    label: String,
    repeatable: bool,
    max_activations: usize,
}

#[derive(Debug, Clone, Serialize)]
struct ManaLifeOptionView {
    pip_id: u32,
    life: u32,
}

#[derive(Debug, Clone, Serialize)]
struct ReservedPaymentSourceView {
    source_id: String,
    source_name: String,
    reason: String,
}

#[derive(Debug, Clone, Serialize)]
struct ManaPaymentView {
    #[serde(flatten)]
    editor: ManaPaymentEditorView,
    cost_context: Vec<String>,
    can_confirm: bool,
    plan_id: String,
    request_hash: String,
    source_name: String,
    pips: Vec<Vec<String>>,
    planned_sources: Vec<PlannedManaSourceView>,
    available_sources: Vec<AvailableManaSourceView>,
    mana_abilities: Vec<ManualManaAbilityView>,
    allocations: Vec<PlannedPipAllocationView>,
    pool_before: ManaPoolView,
    pool_after_activations: ManaPoolView,
    pool_after_payment: ManaPoolView,
    life_to_pay: u32,
    warnings: Vec<String>,
    required_source_ids: Vec<String>,
    excluded_source_ids: Vec<String>,
    preserved_source_ids: Vec<String>,
    prefer_life: bool,
    planning_complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveViewedCards {
    /// Players who completed a prompt displaying this entire transient view.
    /// Presentation only: the view still grants visibility and feeds auditing.
    acknowledged_by: Vec<PlayerId>,
    viewer: PlayerId,
    subject: PlayerId,
    zone: Zone,
    cards: Vec<ObjectId>,
    card_stable_ids: Vec<StableId>,
    public: bool,
    source: Option<ObjectId>,
    description: String,
}

fn stable_id_for_viewed_card(game: &GameState, card: ObjectId) -> StableId {
    game.hidden_card_physical_object(card)
        .map(|(object, _)| object.stable_id)
        .unwrap_or_else(|| StableId::from_raw(card.0))
}

fn stable_ids_for_viewed_cards(game: &GameState, cards: &[ObjectId]) -> Vec<StableId> {
    cards
        .iter()
        .map(|card| stable_id_for_viewed_card(game, *card))
        .collect()
}

impl ActiveViewedCards {
    fn push_unique_card(&mut self, game: &GameState, card: ObjectId) {
        self.push_unique_card_with_stable_id(card, stable_id_for_viewed_card(game, card));
    }

    fn push_unique_card_with_stable_id(&mut self, card: ObjectId, stable_id: StableId) {
        if let Some(index) = self
            .card_stable_ids
            .iter()
            .position(|existing| *existing == stable_id)
        {
            self.cards[index] = card;
            return;
        }
        if let Some(index) = self.cards.iter().position(|existing| *existing == card) {
            if let Some(existing_stable_id) = self.card_stable_ids.get_mut(index) {
                *existing_stable_id = stable_id;
            } else {
                self.card_stable_ids.push(stable_id);
            }
            return;
        }
        if !self.cards.contains(&card) {
            self.cards.push(card);
            self.card_stable_ids.push(stable_id);
        }
    }

    fn stable_id_at(&self, index: usize, card: ObjectId) -> StableId {
        self.card_stable_ids
            .get(index)
            .copied()
            .unwrap_or_else(|| StableId::from_raw(card.0))
    }

    fn resolved_object_id(&self, game: &GameState, index: usize, card: ObjectId) -> ObjectId {
        let stable = self.stable_id_at(index, card);
        if game.hidden_card_physical_object(card).is_some_and(|(object, _)| object.stable_id == stable) {
            return card;
        }
        game.find_object_by_stable_id(stable)
            .filter(|current| *current == card || !game.is_in_shuffled_exile_pile(*current))
            .unwrap_or(card)
    }

    fn contains_object(&self, game: &GameState, card: ObjectId) -> bool {
        if self.cards.contains(&card) {
            return true;
        }
        let Some(object) = game.object(card) else {
            return false;
        };
        !game.is_in_shuffled_exile_pile(card) && self.card_stable_ids.contains(&object.stable_id)
    }
}

fn active_viewed_cards_can_carry_over(
    existing: &ActiveViewedCards,
    next: &ActiveViewedCards,
) -> bool {
    existing.public
        && next.public
        && existing.zone == next.zone
        && existing.subject == next.subject
        && existing.source == next.source
}

fn merge_carried_active_viewed_cards(
    carry: Option<ActiveViewedCards>,
    next: Option<ActiveViewedCards>,
) -> Option<ActiveViewedCards> {
    match (carry, next) {
        (Some(mut carry), Some(next)) if active_viewed_cards_can_carry_over(&carry, &next) => {
            // An answer for the replayed view only covers older carried cards
            // if they are also part of that view.
            let next_covers_carry = carry.cards.iter().enumerate().all(|(index, card)| {
                next.card_stable_ids
                    .contains(&carry.stable_id_at(index, *card))
            });
            carry.acknowledged_by = next
                .acknowledged_by
                .iter()
                .copied()
                .filter(|player| next_covers_carry || carry.acknowledged_by.contains(player))
                .collect();
            for (index, card) in next.cards.iter().copied().enumerate() {
                carry.push_unique_card_with_stable_id(card, next.stable_id_at(index, card));
            }
            carry.viewer = next.viewer;
            carry.description = next.description;
            Some(carry)
        }
        (_, Some(next)) => Some(next),
        (Some(carry), None) => Some(carry),
        (None, None) => None,
    }
}

// Ordered maps: crypto requirement lists are built by iterating these, and
// that order is transmitted/replayed positionally, so it must be identical on
// every peer (std HashMap iteration order is per-instance random on wasm32).
#[derive(Debug, Clone, Default)]
struct CryptoAuditState {
    hidden_by_id: BTreeMap<ObjectId, HiddenAuditCard>,
    hidden_by_key: BTreeMap<(u8, u16, String), HiddenAuditCard>,
    // Compare private inspection rights across a command, even when a spell
    // receives a new object ID as it resolves.
    inspectable_faces: HashSet<(StableId, Zone, PlayerId)>,
    stable_by_id: BTreeMap<ObjectId, StableId>,
    id_by_stable: BTreeMap<StableId, ObjectId>,
    libraries: BTreeMap<PlayerId, Vec<ObjectId>>,
    hands: BTreeMap<PlayerId, Vec<ObjectId>>,
    random_count: u64,
    operation_checkpoint: usize,
}

#[derive(Debug, Clone)]
struct HiddenAuditCard {
    object_id: ObjectId,
    owner: PlayerId,
    zone: Zone,
    slot: u16,
    commitment: String,
    origin_slot: Option<u16>,
    origin_commitment: Option<String>,
    public_slot: Option<u16>,
    public_commitment: Option<String>,
    card: Option<String>,
    face_down: bool,
    foretold: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CryptoRequirementView {
    id: String,
    #[serde(rename = "type")]
    requirement_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    timing: Option<String>,
    owner: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    viewer: Option<u8>,
    zone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    slot: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    object_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commitment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin_slot: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin_commitment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    public_slot: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    public_commitment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    card: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visibility: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    input_commitments: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    before_order: Option<Vec<u64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    after_order: Option<Vec<u64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    random_count_before: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    random_count_after: Option<u64>,
    /// A private view of a card its owner may not look at (an opponent's
    /// Gonti or Praetor's Grasp exiled it face down): the viewer, not the
    /// owner, must produce the opening.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    owner_blind: bool,
}

impl CryptoRequirementView {
    fn hidden_open(
        requirement_type: &str,
        card: &HiddenAuditCard,
        viewer: Option<PlayerId>,
        visibility: &str,
        reason: &str,
    ) -> Self {
        let mut id = format!("{}:{}:{}:{}:{}", requirement_type, card.owner.index(),
            zone_crypto_kind(card.zone), card.slot, card.object_id.0);
        if let Some(viewer) = viewer && viewer != card.owner {
            // Each recipient needs their own encrypted opening.
            id.push_str(&format!(":viewer:{}", viewer.index()));
        }
        Self {
            timing: None,
            id,
            requirement_type: requirement_type.to_string(),
            owner: card.owner.index() as u8,
            viewer: viewer.map(|viewer| viewer.index() as u8),
            zone: zone_crypto_kind(card.zone).to_string(),
            slot: Some(card.slot),
            object_id: Some(card.object_id.0),
            commitment: (!card.commitment.is_empty()).then(|| card.commitment.clone()),
            origin_slot: card.origin_slot,
            origin_commitment: card.origin_commitment.clone(),
            public_slot: card.public_slot,
            public_commitment: card.public_commitment.clone(),
            card: card.card.clone(),
            visibility: Some(visibility.to_string()),
            reason: Some(reason.to_string()),
            count: None,
            from: None,
            to: None,
            input_commitments: None,
            before_order: None,
            after_order: None,
            random_count_before: None,
            random_count_after: None,
            owner_blind: false,
        }
    }
}

fn mana_symbol_display_code(symbol: &ManaSymbol) -> String {
    match symbol {
        ManaSymbol::White => "W".to_string(),
        ManaSymbol::Blue => "U".to_string(),
        ManaSymbol::Black => "B".to_string(),
        ManaSymbol::Red => "R".to_string(),
        ManaSymbol::Green => "G".to_string(),
        ManaSymbol::Colorless => "C".to_string(),
        ManaSymbol::Generic(n) => n.to_string(),
        ManaSymbol::Snow => "S".to_string(),
        ManaSymbol::Life(_) => "P".to_string(),
        ManaSymbol::X => "X".to_string(),
    }
}

fn mana_payment_view_from_pending_cast(
    game: &GameState,
    pending: &ironsmith::game_loop::PendingCast,
    activation_options: &[ManaActivationOptionView],
    manual_abilities: &[ManualManaAbilityView],
) -> Option<ManaPaymentView> {
    if !matches!(
        pending.stage,
        CastStage::PayingMana | CastStage::PayingAssistMana
    ) {
        return None;
    }

    let pips = if !pending.display_mana_pips.is_empty() {
        pending.display_mana_pips.clone()
    } else if let Some(cost) = pending.mana_cost_to_pay.as_ref() {
        ironsmith::game_loop::expand_mana_cost_to_display_pips(
            cost,
            pending.x_value.unwrap_or(0) as usize,
        )
    } else {
        Vec::new()
    };

    if pips.is_empty() {
        return None;
    }

    let payment = pending.pending_mana_payment.as_ref()?;
    let source_name = game
        .object(pending.spell_id)
        .map(|obj| obj.name.to_string())
        .unwrap_or_else(|| "spell".to_string());

    Some(ManaPaymentView {
        editor: mana_payment_editor_view(game, payment, activation_options),
        cost_context: cast_payment_cost_context(game, pending),
        can_confirm: payment.plan.payable,
        plan_id: payment.plan.id.to_string(),
        request_hash: payment.plan.request_hash.to_string(),
        source_name,
        pips: pips
            .into_iter()
            .map(|pip| pip.iter().map(mana_symbol_display_code).collect())
            .collect(),
        planned_sources: planned_mana_source_views(game, payment),
        available_sources: available_mana_source_views(game, payment),
        mana_abilities: manual_abilities.to_vec(),
        allocations: planned_pip_allocation_views(payment),
        pool_before: (&payment.plan.pool_before).into(),
        pool_after_activations: (&payment.plan.expected_pool_after_activations).into(),
        pool_after_payment: (&payment.plan.expected_pool_after_payment).into(),
        life_to_pay: payment.plan.life_to_pay,
        warnings: payment
            .plan
            .warnings
            .iter()
            .map(|warning| format!("{warning:?}"))
            .collect(),
        required_source_ids: payment
            .request
            .preferences
            .required_sources
            .iter()
            .map(|id| id.0.to_string())
            .collect(),
        excluded_source_ids: payment
            .request
            .preferences
            .excluded_sources
            .iter()
            .map(|id| id.0.to_string())
            .collect(),
        preserved_source_ids: payment
            .request
            .preferences
            .preserve_sources
            .iter()
            .map(|id| id.0.to_string())
            .collect(),
        prefer_life: payment.request.preferences.prefer_life,
        planning_complete: payment.planning_complete,
    })
}

fn mana_payment_view_from_pending_activation(
    game: &GameState,
    pending: &ironsmith::game_loop::PendingActivation,
    activation_options: &[ManaActivationOptionView],
    manual_abilities: &[ManualManaAbilityView],
) -> Option<ManaPaymentView> {
    if !matches!(pending.stage, ActivationStage::PayingMana) {
        return None;
    }

    let pips = if !pending.display_mana_pips.is_empty() {
        pending.display_mana_pips.clone()
    } else if let Some(cost) = pending.mana_cost_to_pay.as_ref() {
        ironsmith::game_loop::expand_mana_cost_to_display_pips(cost, pending.x_value.unwrap_or(0))
    } else {
        Vec::new()
    };

    if pips.is_empty() {
        return None;
    }

    let payment = pending.pending_mana_payment.as_ref()?;
    Some(ManaPaymentView {
        editor: mana_payment_editor_view(game, payment, activation_options),
        cost_context: vec!["Activated ability".to_string()],
        can_confirm: payment.plan.payable,
        plan_id: payment.plan.id.to_string(),
        request_hash: payment.plan.request_hash.to_string(),
        source_name: pending.source_name.clone(),
        pips: pips
            .into_iter()
            .map(|pip| pip.iter().map(mana_symbol_display_code).collect())
            .collect(),
        planned_sources: planned_mana_source_views(game, payment),
        available_sources: available_mana_source_views(game, payment),
        mana_abilities: manual_abilities.to_vec(),
        allocations: planned_pip_allocation_views(payment),
        pool_before: (&payment.plan.pool_before).into(),
        pool_after_activations: (&payment.plan.expected_pool_after_activations).into(),
        pool_after_payment: (&payment.plan.expected_pool_after_payment).into(),
        life_to_pay: payment.plan.life_to_pay,
        warnings: payment
            .plan
            .warnings
            .iter()
            .map(|warning| format!("{warning:?}"))
            .collect(),
        required_source_ids: payment
            .request
            .preferences
            .required_sources
            .iter()
            .map(|id| id.0.to_string())
            .collect(),
        excluded_source_ids: payment
            .request
            .preferences
            .excluded_sources
            .iter()
            .map(|id| id.0.to_string())
            .collect(),
        preserved_source_ids: payment
            .request
            .preferences
            .preserve_sources
            .iter()
            .map(|id| id.0.to_string())
            .collect(),
        prefer_life: payment.request.preferences.prefer_life,
        planning_complete: payment.planning_complete,
    })
}

fn mana_payment_view_from_context(
    game: &GameState,
    context: &ironsmith::decisions::context::ManaPaymentContext,
    activation_options: &[ManaActivationOptionView],
    manual_abilities: &[ManualManaAbilityView],
) -> ManaPaymentView {
    let payment = ironsmith::mana_payment::PendingManaPayment::new(
        context.request.clone(),
        context.plan.clone(),
    );
    let pips = ironsmith::game_loop::expand_mana_cost_to_display_pips(
        &context.request.cost,
        context.request.x_value as usize,
    );
    ManaPaymentView {
        editor: mana_payment_editor_view(game, &payment, activation_options),
        cost_context: Vec::new(),
        can_confirm: context.plan.payable,
        plan_id: context.plan.id.to_string(),
        request_hash: context.plan.request_hash.to_string(),
        source_name: game
            .object(context.source)
            .map(|object| object.name.to_string())
            .unwrap_or_else(|| context.subject.clone()),
        pips: pips
            .into_iter()
            .map(|pip| pip.iter().map(mana_symbol_display_code).collect())
            .collect(),
        planned_sources: planned_mana_source_views(game, &payment),
        available_sources: available_mana_source_views(game, &payment),
        mana_abilities: manual_abilities.to_vec(),
        allocations: planned_pip_allocation_views(&payment),
        pool_before: (&context.plan.pool_before).into(),
        pool_after_activations: (&context.plan.expected_pool_after_activations).into(),
        pool_after_payment: (&context.plan.expected_pool_after_payment).into(),
        life_to_pay: context.plan.life_to_pay,
        warnings: context
            .plan
            .warnings
            .iter()
            .map(|warning| format!("{warning:?}"))
            .collect(),
        required_source_ids: context
            .request
            .preferences
            .required_sources
            .iter()
            .map(|id| id.0.to_string())
            .collect(),
        excluded_source_ids: context
            .request
            .preferences
            .excluded_sources
            .iter()
            .map(|id| id.0.to_string())
            .collect(),
        preserved_source_ids: context
            .request
            .preferences
            .preserve_sources
            .iter()
            .map(|id| id.0.to_string())
            .collect(),
        prefer_life: context.request.preferences.prefer_life,
        planning_complete: true,
    }
}

fn cast_payment_cost_context(
    game: &GameState,
    pending: &ironsmith::game_loop::PendingCast,
) -> Vec<String> {
    use ironsmith::alternative_cast::CastingMethod;
    let object = game.object(pending.spell_id);
    fn method_label(method: &CastingMethod, object: Option<&ironsmith::object::Object>) -> String {
        match method {
            CastingMethod::ExactPermission { origin, .. } => method_label(origin, object),
            CastingMethod::AlternativePrice { .. } => "Alternative price".to_string(),
            CastingMethod::Normal => "Normal cast".to_string(),
            CastingMethod::FaceDown | CastingMethod::FaceDownPlayFrom { .. } => "Face down".to_string(),
            CastingMethod::SplitOtherHalf => "Other half".to_string(),
            CastingMethod::Fuse => "Fuse".to_string(),
            CastingMethod::GrantedEscape { .. } => "Escape".to_string(),
            CastingMethod::GrantedFlashback => "Flashback".to_string(),
            CastingMethod::Alternative(index)
            | CastingMethod::PlayFrom {
                use_alternative: Some(index),
                ..
            }
            | CastingMethod::SplitOtherHalfPlayFrom {
                use_alternative: Some(index),
                ..
            } => object
                .and_then(|object| object.alternative_casts.get(*index))
                .map(|method| method.name().to_string())
                .unwrap_or_else(|| "Alternative cost".to_string()),
            CastingMethod::PlayFrom { .. } | CastingMethod::SplitOtherHalfPlayFrom { use_alternative: None, .. } => "Granted cast".to_string(),
        }
    }
    let method = method_label(&pending.casting_method, object);
    let mut result = vec![method];
    if pending.base_mana_cost_waived {
        result.push("Base mana cost waived".to_string());
    }
    if let Some(x) = pending.x_value {
        result.push(format!("X = {x}"));
    }
    if let Some(object) = object {
        for (index, cost) in object.optional_costs.iter().enumerate() {
            let times = pending.optional_costs_paid.times_paid(index);
            if times > 0 {
                result.push(format!("{} ×{times}", cost.source_label));
            }
        }
    }
    result
}

fn mana_selection_names(colors: &[ironsmith::color::Color]) -> Vec<String> {
    if colors.is_empty() {
        return vec!["colorless".to_owned()];
    }
    colors.iter().map(|color| color.name().to_ascii_lowercase()).collect()
}

fn mana_activation_option_views(
    game: &GameState,
    request: &ironsmith::mana_payment::ManaPaymentRequest,
) -> Result<Vec<ManaActivationOptionView>, ironsmith::effects::ExecutionError> {
    let counters = snapshot_id_counters();
    let options = ironsmith::mana_payment::mana_payment_ready_activation_inventory_checked(
        game, request, || WasmReplayDecisionMaker::new(&[]));
    restore_id_counters(counters);
    options.map(|options| mana_activation_views_from_inventory(game, request, &options))
}

fn mana_activation_views_from_inventory(
    game: &GameState,
    request: &ironsmith::mana_payment::ManaPaymentRequest,
    options: &[ironsmith::mana_payment::ManaPaymentActivationOption],
) -> Vec<ManaActivationOptionView> {
    options
        .iter()
        .filter(|option| {
            if request.reason.is_mana_ability() && option.source == request.source
            {
                return false;
            }
            // An unrestricted simulation uses a fallback color. Offer the explicit
            // color instead when it produces the same output; manual activation is
            // still available for instructions needing further choices.
            option.color_restriction.is_some()
                || !options.iter().any(|other| {
                    other.source == option.source
                        && other.ability_index == option.ability_index
                        && other.color_restriction.is_some()
                        && other.expected_mana == option.expected_mana
                })
        })
        .map(|option| ManaActivationOptionView {
            source_id: option.source.0.to_string(),
            source_name: game
                .object(option.source)
                .map(|o| o.name.to_string())
                .unwrap_or_else(|| format!("Object #{}", option.source.0)),
            ability_index: option.ability_index,
            color_restriction: option.color_restriction.as_deref().map(mana_selection_names),
            expected_mana: (&option.expected_mana).into(),
            label: current_ability_action_text(game, option.source, option.ability_index)
                .unwrap_or_else(|| "Mana ability".to_string()),
            repeatable: option.repeatable,
            max_activations: option.max_activations,
        })
        .collect()
}

fn mana_payment_editor_view(
    game: &GameState,
    payment: &ironsmith::mana_payment::PendingManaPayment,
    activation_options: &[ManaActivationOptionView],
) -> ManaPaymentEditorView {
    let request = &payment.request;
    let preferences = &request.preferences;
    let mut life_request = request.clone();
    life_request.preferences.prefer_life = false;
    life_request.preferences.required_life_pips.clear();
    let source_name = |source| {
        game.object(source)
            .map(|o| o.name.to_string())
            .unwrap_or_else(|| format!("Object #{}", source.0))
    };
    ManaPaymentEditorView {
        payment_pips: ironsmith::mana_payment::mana_payment_expanded_pips(game, request)
            .into_iter()
            .map(|pip| pip.iter().map(mana_symbol_display_code).collect())
            .collect(),
        transaction_id: ironsmith::mana_payment::mana_payment_transaction_id(request).to_string(),
        fixed_excluded_source_ids: request.reserved_tap_sources.iter().map(|id| id.0.to_string()).collect(),
        fixed_activation_excluded_source_ids: request.activation_excluded_sources.iter().map(|id| id.0.to_string()).collect(),
        required_activations: preferences
            .required_activations
            .iter()
            .map(|selected| ManaPaymentActivationCommand {
                source_id: selected.source.0.to_string(),
                ability_index: selected.ability_index,
                color_restriction: selected.color_restriction.as_deref().map(mana_selection_names),
            })
            .collect(),
        required_alternatives: preferences
            .required_alternatives
            .iter()
            .map(|selected| ManaPaymentAlternativeCommand {
                source_id: selected.source.0.to_string(),
                payment_kind: format!("{:?}", selected.kind).to_ascii_lowercase(),
            })
            .collect(),
        required_life_pips: preferences
            .required_life_pips
            .iter()
            .map(|pip| pip.0)
            .collect(),
        x_allocation: preferences.x_allocation.map(|allocation| allocation.0),
        planned_x_allocation: payment.plan.mana_cost_after_alternatives.required_x_allocation().map(|allocation| allocation.0),
        x_spending_rules: request.cost.spending_restrictions().iter()
            .filter(|rule| matches!(rule, ironsmith_core::mana::ManaSpendingRestriction::OnX { .. }))
            .map(|rule| rule.cast_description(false)).collect(),
        activation_options: activation_options.to_vec(),
        activation_options_complete: true,
        life_options: ironsmith::mana_payment::mana_payment_life_options(game, &life_request)
            .into_iter()
            .map(|(pip, life)| ManaLifeOptionView {
                pip_id: pip.0,
                life,
            })
            .collect(),
        reserved_sources: request
            .reserved_tap_sources
            .iter()
            .map(|source| ReservedPaymentSourceView {
                source_id: source.0.to_string(),
                source_name: source_name(*source),
                reason: "Reserved for a tap cost".to_string(),
            })
            .chain(request.reserved_graveyard_sources.iter().map(|source| {
                ReservedPaymentSourceView {
                    source_id: source.0.to_string(),
                    source_name: source_name(*source),
                    reason: "Reserved for an exile cost".to_string(),
                }
            }))
            .chain(request.reserved_permanent_sources.iter().map(|source| {
                ReservedPaymentSourceView {
                    source_id: source.0.to_string(),
                    source_name: source_name(*source),
                    reason: "Reserved for sacrifice; may tap first".to_string(),
                }
            }))
            .collect(),
    }
}

fn planned_mana_source_views(
    game: &GameState,
    payment: &ironsmith::mana_payment::PendingManaPayment,
) -> Vec<PlannedManaSourceView> {
    let mut sources = payment
        .plan
        .mana_ability_steps
        .iter()
        .map(|step| PlannedManaSourceView {
            source_id: step.source.0.to_string(),
            source_name: game
                .object(step.source)
                .map(|object| object.name.to_string())
                .unwrap_or_else(|| format!("Object #{}", step.source.0)),
            payment_kind: "mana_ability".to_string(),
            ability_index: step.ability_index,
            color_restriction: step.color_restriction.as_deref()
                .map(mana_selection_names).unwrap_or_default(),
            expected_mana: (&step.expected_mana).into(),
            undo_safe: step.undo_safe,
            required: payment
                .request
                .preferences
                .required_sources
                .contains(&step.source)
                || payment
                    .request
                    .preferences
                    .required_activations
                    .iter()
                    .any(|selected| {
                        selected.source == step.source
                            && selected.ability_index == step.ability_index
                            && selected.color_restriction == step.color_restriction
                    }),
            preserved: payment
                .request
                .preferences
                .preserve_sources
                .contains(&step.source),
        })
        .collect::<Vec<_>>();
    for allocation in &payment.plan.allocations {
        let (source, payment_kind) = match allocation.payment {
            ironsmith::mana_payment::PlannedPipPayment::Convoke(source) => (source, "convoke"),
            ironsmith::mana_payment::PlannedPipPayment::Improvise(source) => (source, "improvise"),
            ironsmith::mana_payment::PlannedPipPayment::Delve(source) => (source, "delve"),
            ironsmith::mana_payment::PlannedPipPayment::Waterbend(source) => (source, "waterbend"),
            ironsmith::mana_payment::PlannedPipPayment::PutMinusOneCounter(source) => (source, "put_minus_one_counter"),
            _ => continue,
        };
        if sources
            .iter()
            .any(|candidate| candidate.source_id == source.0.to_string())
        {
            continue;
        }
        sources.push(PlannedManaSourceView {
            source_id: source.0.to_string(),
            source_name: game
                .object(source)
                .map(|object| object.name.to_string())
                .unwrap_or_else(|| format!("Object #{}", source.0)),
            payment_kind: payment_kind.to_string(),
            ability_index: 0,
            color_restriction: Vec::new(),
            expected_mana: (&ironsmith::player::ManaPool::default()).into(),
            undo_safe: false,
            required: payment
                .request
                .preferences
                .required_sources
                .contains(&source)
                || payment
                    .request
                    .preferences
                    .required_alternatives
                    .iter()
                    .any(|selected| selected.source == source),
            preserved: payment
                .request
                .preferences
                .preserve_sources
                .contains(&source),
        });
    }
    sources
}

fn planned_pip_allocation_views(
    payment: &ironsmith::mana_payment::PendingManaPayment,
) -> Vec<PlannedPipAllocationView> {
    payment
        .plan
        .allocations
        .iter()
        .map(|allocation| {
            let (payment_kind, source_id, symbol, life) = match allocation.payment {
                ironsmith::mana_payment::PlannedPipPayment::Mana(symbol) => (
                    "mana".to_string(),
                    None,
                    Some(mana_symbol_display_code(&symbol)),
                    None,
                ),
                ironsmith::mana_payment::PlannedPipPayment::Life(amount) => {
                    ("life".to_string(), None, None, Some(amount))
                }
                ironsmith::mana_payment::PlannedPipPayment::Convoke(source) => (
                    "convoke".to_string(),
                    Some(source.0.to_string()),
                    None,
                    None,
                ),
                ironsmith::mana_payment::PlannedPipPayment::Improvise(source) => (
                    "improvise".to_string(),
                    Some(source.0.to_string()),
                    None,
                    None,
                ),
                ironsmith::mana_payment::PlannedPipPayment::Waterbend(source) => {
                    ("waterbend".to_string(), Some(source.0.to_string()), None, None)
                }
                ironsmith::mana_payment::PlannedPipPayment::PutMinusOneCounter(source) => {
                    ("put_minus_one_counter".to_string(), Some(source.0.to_string()), None, None)
                }
                ironsmith::mana_payment::PlannedPipPayment::Delve(source) => {
                    ("delve".to_string(), Some(source.0.to_string()), None, None)
                }
                ironsmith::mana_payment::PlannedPipPayment::Assist { player, symbol } => (
                    "assist".to_string(),
                    Some(player.0.to_string()),
                    Some(mana_symbol_display_code(&symbol)),
                    None,
                ),
            };
            PlannedPipAllocationView {
                pip_id: allocation.pip.0,
                printed_index: allocation.printed_index,
                payment_kind,
                source_id,
                symbol,
                life,
            }
        })
        .collect()
}

fn available_mana_source_views(
    game: &GameState,
    payment: &ironsmith::mana_payment::PendingManaPayment,
) -> Vec<AvailableManaSourceView> {
    ironsmith::mana_payment::mana_payment_source_inventory(game, &payment.request)
        .into_iter()
        .map(|source| AvailableManaSourceView {
            source_id: source.source.0.to_string(),
            source_name: game
                .object(source.source)
                .map(|object| object.name.to_string())
                .unwrap_or_else(|| format!("Object #{}", source.source.0)),
            payment_kinds: source
                .kinds
                .into_iter()
                .map(|kind| if kind == ironsmith::mana_payment::ManaPaymentSourceKind::PutMinusOneCounter { "put_minus_one_counter".into() } else { format!("{kind:?}").to_ascii_lowercase() })
                .collect(),
        })
        .collect()
}

fn merge_active_viewed_cards(
    game: &GameState,
    current: &mut Option<ActiveViewedCards>,
    viewer: PlayerId,
    cards: &[ObjectId],
    ctx: &ironsmith::decisions::context::ViewCardsContext,
) {
    let can_merge = current
        .as_ref()
        .is_some_and(|existing| viewed_cards_can_merge(existing, viewer, ctx));

    if can_merge {
        if let Some(existing) = current.as_mut() {
            // A new viewing event needs acknowledgement even when its cards
            // and description happen to match the previous event.
            existing.acknowledged_by.clear();
            for &card in cards {
                existing.push_unique_card(game, card);
            }
        }
        return;
    }

    *current = Some(ActiveViewedCards {
        acknowledged_by: Vec::new(),
        viewer,
        subject: ctx.subject,
        zone: ctx.zone,
        cards: cards.to_vec(),
        card_stable_ids: stable_ids_for_viewed_cards(game, cards),
        public: ctx.public,
        source: ctx.source,
        description: ctx.description.clone(),
    });
}

fn viewed_cards_can_merge(
    existing: &ActiveViewedCards,
    viewer: PlayerId,
    ctx: &ironsmith::decisions::context::ViewCardsContext,
) -> bool {
    existing.public == ctx.public
        && existing.zone == ctx.zone
        && existing.source == ctx.source
        && existing.description == ctx.description
        && if existing.zone == Zone::Hand {
            existing.subject == ctx.subject
        } else if ctx.public {
            true
        } else {
            existing.viewer == viewer && existing.subject == ctx.subject
        }
}

fn audit_viewed_cards_can_merge(
    existing: &ActiveViewedCards,
    viewer: PlayerId,
    ctx: &ironsmith::decisions::context::ViewCardsContext,
) -> bool {
    existing.public == ctx.public
        && existing.zone == ctx.zone
        && existing.source == ctx.source
        && existing.description == ctx.description
        && existing.subject == ctx.subject
        && if ctx.public {
            true
        } else {
            existing.viewer == viewer
        }
}

fn merge_audit_viewed_cards(
    game: &GameState,
    current: &mut Vec<ActiveViewedCards>,
    viewer: PlayerId,
    cards: &[ObjectId],
    ctx: &ironsmith::decisions::context::ViewCardsContext,
) {
    if let Some(existing) = current
        .iter_mut()
        .find(|existing| audit_viewed_cards_can_merge(existing, viewer, ctx))
    {
        for &card in cards {
            existing.push_unique_card(game, card);
        }
        return;
    }

    current.push(ActiveViewedCards {
        acknowledged_by: Vec::new(),
        viewer,
        subject: ctx.subject,
        zone: ctx.zone,
        cards: cards.to_vec(),
        card_stable_ids: stable_ids_for_viewed_cards(game, cards),
        public: ctx.public,
        source: ctx.source,
        description: ctx.description.clone(),
    });
}

fn merge_hidden_decision_views(
    game: &GameState,
    current: &mut Option<ActiveViewedCards>,
    audit: &mut Vec<ActiveViewedCards>,
    ctx: &DecisionContext,
) {
    for view in ctx.hidden_card_views() {
        if view.visibility == DecisionHiddenCardVisibility::None || view.object_ids.is_empty() {
            continue;
        }

        // Ordered: audit/active viewed-card order feeds crypto requirements.
        let mut grouped: BTreeMap<(PlayerId, Zone), Vec<ObjectId>> = BTreeMap::new();
        for &id in &view.object_ids {
            let Some(object) = game.object(id) else {
                continue;
            };
            if !object.zone.is_hidden() && game.hidden_card_info(id).is_none() {
                continue;
            }
            grouped
                .entry((object.owner, object.zone))
                .or_default()
                .push(id);
        }

        for ((subject, zone), cards) in grouped {
            if cards.is_empty() {
                continue;
            }
            match view.visibility {
                DecisionHiddenCardVisibility::PrivateToDecisionPlayer => {
                    let rules_player = ctx.player();
                    let view_ctx = ViewCardsContext::new(
                        rules_player,
                        subject,
                        ctx.source(),
                        zone,
                        view.description.clone(),
                    );
                    merge_active_viewed_cards(game, current, rules_player, &cards, &view_ctx);
                    for viewer in game.private_information_viewers_for(rules_player, zone) {
                        let audit_ctx = ViewCardsContext::new(
                            viewer,
                            subject,
                            ctx.source(),
                            zone,
                            view.description.clone(),
                        );
                        merge_audit_viewed_cards(game, audit, viewer, &cards, &audit_ctx);
                    }
                }
                DecisionHiddenCardVisibility::Public => {
                    for viewer_idx in 0..game.players.len() {
                        let viewer = PlayerId::from_index(viewer_idx as u8);
                        let view_ctx = ViewCardsContext::new(
                            viewer,
                            subject,
                            ctx.source(),
                            zone,
                            view.description.clone(),
                        )
                        .with_public(true);
                        merge_active_viewed_cards(game, current, viewer, &cards, &view_ctx);
                        merge_audit_viewed_cards(game, audit, viewer, &cards, &view_ctx);
                    }
                }
                DecisionHiddenCardVisibility::None => {}
            }
        }
    }
}

fn stack_revealed_view(game: &GameState) -> Option<ActiveViewedCards> {
    for entry in game.stack.iter().rev() {
        if let Some(source_snapshot) = entry
            .source_snapshot
            .as_ref()
            .filter(|snapshot| snapshot.zone.is_hidden())
        {
            // Miracle keeps this exact hand arrival revealed while any of
            // its accepted linked triggers (including copies) remains. A
            // stale trigger does not disclose a later incarnation of the card.
            if let Some(drawn) = entry.triggering_event.as_ref()
                .and_then(|event| event.downcast::<ironsmith::events::CardsDrawnEvent>())
                && let Some(decision) = &drawn.miracle
                && let Some(proof) = decision.revealed_instances().iter()
                    .find(|proof| proof.card == source_snapshot.object_id)
                && !game.object(proof.card).is_some_and(|object|
                    object.zone == Zone::Hand && object.stable_id == proof.stable_id && object.owner == proof.player)
            {
                continue;
            }
            return Some(ActiveViewedCards {
                acknowledged_by: Vec::new(),
                viewer: entry.controller,
                subject: source_snapshot.owner,
                zone: source_snapshot.zone,
                cards: vec![source_snapshot.object_id],
                card_stable_ids: vec![source_snapshot.stable_id],
                public: true,
                source: Some(entry.object_id),
                description: "Revealed while on the stack".to_string(),
            });
        }

        let Some(revealed) = entry.tagged_objects.get(&ironsmith::tag::TagKey::from(
            ironsmith::effects::PUBLIC_REVEALED_TAG,
        )) else {
            continue;
        };
        let hidden: Vec<_> = revealed
            .iter()
            .filter(|snapshot| snapshot.zone.is_hidden())
            .cloned()
            .collect();
        let Some(first) = hidden.first() else {
            continue;
        };
        let first_owner = first.owner;
        let first_zone = first.zone;

        let mut cards = Vec::new();
        let mut card_stable_ids = Vec::new();
        for snapshot in hidden {
            if snapshot.owner == first_owner
                && snapshot.zone == first_zone
                && !cards.contains(&snapshot.object_id)
            {
                cards.push(snapshot.object_id);
                card_stable_ids.push(snapshot.stable_id);
            }
        }

        if !cards.is_empty() {
            return Some(ActiveViewedCards {
                acknowledged_by: Vec::new(),
                viewer: entry.controller,
                subject: first_owner,
                zone: first_zone,
                cards,
                card_stable_ids,
                public: true,
                source: Some(entry.object_id),
                description: "Revealed while on the stack".to_string(),
            });
        }
    }

    None
}

/// Whether the rules let `viewer` look at `id` in its current zone
/// (CR 406.3 / 708.5 / 722.4), independent of ownership: an owner may not
/// look at its own card an opponent exiled face down (Gonti, Praetor's
/// Grasp), nor at a face-down permanent it owns but does not control.
pub(crate) fn hidden_object_viewable_by_player(
    game: &GameState,
    id: ObjectId,
    viewer: PlayerId,
) -> bool {
    game.physical_card_viewable_by(id, viewer)
}

fn zone_crypto_kind(zone: Zone) -> &'static str {
    match zone {
        Zone::Library => "library",
        Zone::Hand => "hand",
        Zone::Exile => "face_down_exile",
        Zone::Battlefield => "face_down_permanent",
        _ => "hidden_zone",
    }
}

fn battlefield_has_static_ability(game: &GameState, ability_id: StaticAbilityId) -> bool {
    game.battlefield.iter().any(|id| {
        game.object(*id)
            .is_some_and(|_| game.object_has_static_ability_id(*id, ability_id))
    })
}

fn can_view_own_library_top(game: &GameState, player: PlayerId) -> bool {
    game.effect_store.grant_registry.grants_private_library_top_view(game, player) || game.battlefield.iter().any(|id| {
        game.object(*id).is_some_and(|object| {
            game.current_controller(*id).unwrap_or(object.owner) == player
                && game.object_has_static_ability_id(*id, StaticAbilityId::LookAtTopCardOfLibrary)
        })
    })
}

fn library_top_revealed_by_static_ability(game: &GameState, player: PlayerId) -> bool {
    battlefield_has_static_ability(game, StaticAbilityId::AllPlayersLookAtTopCardsOfLibraries)
        || game.battlefield.iter().any(|id| {
            game.object(*id).is_some_and(|object| {
                game.current_controller(*id).unwrap_or(object.owner) == player
                    && game.object_has_static_ability_id(
                        *id,
                        StaticAbilityId::AllPlayersLookAtYourTopLibraryCard,
                    )
            })
        })
}

fn hand_revealed_by_static_ability(game: &GameState, player: PlayerId) -> bool {
    game.hand_is_public(player)
}

fn append_static_visibility_views(game: &GameState, views: &mut Vec<ActiveViewedCards>, window: StaticLibraryTopVisibilityWindow<'_>) {
    let public_viewer = PlayerId::from_index(0);
    for player in &game.players {
        if let Some(&top_card) = player.library.last()
            && window.allows(game, player.id)
        {
            if library_top_revealed_by_static_ability(game, player.id) {
                views.push(ActiveViewedCards {
                    acknowledged_by: Vec::new(),
                    viewer: public_viewer,
                    subject: player.id,
                    zone: Zone::Library,
                    cards: vec![top_card],
                    card_stable_ids: stable_ids_for_viewed_cards(game, &[top_card]),
                    public: true,
                    source: None,
                    description: "Static ability reveals the top card of a library".to_string(),
                });
            } else if can_view_own_library_top(game, player.id) {
                for viewer in game.private_information_viewers_for(player.id, Zone::Library) {
                    views.push(ActiveViewedCards {
                        acknowledged_by: Vec::new(),
                        viewer,
                        subject: player.id,
                        zone: Zone::Library,
                        cards: vec![top_card],
                        card_stable_ids: stable_ids_for_viewed_cards(game, &[top_card]),
                        public: false,
                        source: None,
                        description: "Static ability allows viewing the top card of a library"
                            .to_string(),
                    });
                }
            }
            // A resolved permission over another player's library top
            // ("look at the top card of their library any time") is a
            // private view for its beneficiary only.
            if !library_top_revealed_by_static_ability(game, player.id) {
                for viewer in game.players.iter().map(|other| other.id).filter(|id| *id != player.id) {
                    if game
                        .effect_store
                        .grant_registry
                        .grants_private_library_top_view_of(game, viewer, player.id)
                    {
                        views.push(ActiveViewedCards {
                            acknowledged_by: Vec::new(),
                            viewer,
                            subject: player.id,
                            zone: Zone::Library,
                            cards: vec![top_card],
                            card_stable_ids: stable_ids_for_viewed_cards(game, &[top_card]),
                            public: false,
                            source: None,
                            description: "Permission allows viewing the top card of another player's library"
                                .to_string(),
                        });
                    }
                }
            }
        }

        let whole_hand = hand_revealed_by_static_ability(game, player.id);
        let cards = if whole_hand {
            player.hand.to_vec()
        } else {
            let mut cards: Vec<_> = game.individually_revealed_hand_cards(player.id).collect();
            cards.sort_unstable();
            cards.dedup();
            cards
        };
        if !cards.is_empty() {
            views.push(ActiveViewedCards {
                acknowledged_by: Vec::new(),
                viewer: public_viewer,
                subject: player.id,
                zone: Zone::Hand,
                card_stable_ids: stable_ids_for_viewed_cards(game, &cards),
                cards,
                public: true,
                source: None,
                description: if whole_hand { "Static ability reveals a player's hand" } else { "Publicly revealed hand cards" }.to_string(),
            });
        }
    }
}

fn append_new_face_down_views(
    game: &GameState,
    before: &CryptoAuditState,
    after: &CryptoAuditState,
    views: &mut Vec<ActiveViewedCards>,
) {
    let mut groups = BTreeMap::<(PlayerId, PlayerId, Zone), Vec<ObjectId>>::new();
    for card in after.hidden_by_id.values() {
        if !card.face_down || !matches!(card.zone, Zone::Stack | Zone::Battlefield) {
            continue;
        }
        let Some((object, _)) = game.hidden_card_physical_object(card.object_id) else { continue };
        // A known card can be cast face down from hand, then resolve face down.
        let previous_zone = if card.zone == Zone::Stack { Zone::Hand } else { Zone::Stack };
        for player in &game.players {
            let entitlement = (object.stable_id, card.zone, player.id);
            if after.inspectable_faces.contains(&entitlement)
                && !before.inspectable_faces.contains(&entitlement)
                && !before.inspectable_faces.contains(&(object.stable_id, previous_zone, player.id))
            {
                groups.entry((card.owner, player.id, card.zone)).or_default().push(card.object_id);
            }
        }
    }
    for ((subject, viewer, zone), cards) in groups {
        views.push(ActiveViewedCards {
            acknowledged_by: Vec::new(), viewer, subject, zone,
            card_stable_ids: cards.iter().map(|id| game.hidden_card_physical_object(*id)
                .expect("tracked face-down card").0.stable_id).collect(), cards,
            public: false, source: None, description: "Look at a face-down card".into(),
        });
    }
}

fn hidden_audit_key(card: &HiddenAuditCard) -> (u8, u16, String) {
    (card.owner.index() as u8, card.slot, card.commitment.clone())
}

fn push_requirement_unique(
    requirements: &mut Vec<CryptoRequirementView>,
    seen: &mut HashSet<String>,
    requirement: CryptoRequirementView,
) {
    if seen.insert(requirement.id.clone()) {
        requirements.push(requirement);
    }
}

fn push_hidden_move_requirements(
    requirements: &mut Vec<CryptoRequirementView>,
    seen: &mut HashSet<String>,
    before_card: &HiddenAuditCard,
    after_card: &HiddenAuditCard,
    reason: &str,
) {
    let moved = CryptoRequirementView {
        timing: None,
        id: format!(
            "hidden_move:{}:{}:{}:{}:{}",
            before_card.owner.index(),
            zone_crypto_kind(before_card.zone),
            zone_crypto_kind(after_card.zone),
            before_card.slot,
            after_card.object_id.0
        ),
        requirement_type: "hidden_move".to_string(),
        owner: before_card.owner.index() as u8,
        viewer: None,
        zone: zone_crypto_kind(after_card.zone).to_string(),
        slot: Some(before_card.slot),
        object_id: Some(after_card.object_id.0),
        commitment: (!after_card.commitment.is_empty()).then(|| after_card.commitment.clone()),
        origin_slot: after_card.origin_slot,
        origin_commitment: after_card.origin_commitment.clone(),
        public_slot: after_card.public_slot,
        public_commitment: after_card.public_commitment.clone(),
        card: after_card.card.clone(),
        visibility: None,
        reason: Some(reason.to_string()),
        count: None,
        from: Some(zone_crypto_kind(before_card.zone).to_string()),
        to: Some(zone_crypto_kind(after_card.zone).to_string()),
        input_commitments: None,
        before_order: None,
        after_order: None,
        random_count_before: None,
        random_count_after: None,
        owner_blind: false,
    };
    push_requirement_unique(requirements, seen, moved);

    if before_card.zone == Zone::Library && after_card.zone == Zone::Hand {
        push_requirement_unique(
            requirements,
            seen,
            CryptoRequirementView::hidden_open(
                "private_open",
                after_card,
                Some(after_card.owner),
                "owner_only",
                "hidden library card moved to hand",
            ),
        );
    }

    // CR 708.9 / 708.10: a face-down spell or permanent that leaves the stack
    // or the battlefield is revealed by its owner, wherever it goes; a
    // face-down card that reaches a public zone face up is revealed too. Peers
    // that hold only a placeholder do not know the card, so the requirement
    // is emitted from public facts alone (the face-down flag and the zones)
    // and every peer demands the owner's opening, which is then verified
    // against the card's commitment and its face-down cast obligation.
    let face_down_left_stack_or_battlefield = before_card.face_down
        && matches!(before_card.zone, Zone::Stack | Zone::Battlefield)
        && before_card.zone != after_card.zone;
    let face_down_became_public = before_card.face_down
        && !after_card.zone.is_hidden()
        && before_card.zone != after_card.zone;
    let reveals_face_down_card = (face_down_left_stack_or_battlefield || face_down_became_public)
        && !after_card.face_down
        && !after_card.foretold;
    let public_reason = if reveals_face_down_card {
        Some("face-down card revealed as it left the stack or battlefield")
    } else if after_card.zone.is_public() && !after_card.face_down && !after_card.foretold {
        // Disclosure follows the public move even when neither peer knows the
        // identity yet (for example, milling a concealed library card).
        Some("hidden card moved to a public zone")
    } else {
        None
    };
    if let Some(reason) = public_reason {
        let mut opening = CryptoRequirementView::hidden_open(
            "public_open", after_card, None, "public", reason,
        );
        opening.from = Some(zone_crypto_kind(before_card.zone).to_string());
        opening.to = Some(zone_crypto_kind(after_card.zone).to_string());
        push_requirement_unique(requirements, seen, opening);
    }

}

fn prepare_preview_public_move_openings(
    requirements: &mut [CryptoRequirementView],
    before: &CryptoAuditState,
) {
    for requirement in requirements {
        if requirement.requirement_type != "public_open" || requirement.from.is_none() {
            continue;
        }
        let Some(card) = before.hidden_by_id.values().find(|card| {
            card.owner.index() as u8 == requirement.owner
                && ((Some(card.slot) == requirement.slot
                    && Some(card.commitment.as_str()) == requirement.commitment.as_deref())
                    || (card.public_slot.is_some()
                        && card.public_slot == requirement.public_slot
                        && card.public_commitment == requirement.public_commitment))
        }) else {
            // A card produced only during this command has no pre-command
            // object to hydrate; it must keep the ordinary post timing.
            continue;
        };
        requirement.timing = Some("pre".to_string());
        requirement.object_id = Some(card.object_id.0);
        // Authorization must use the same public ciphertext on every peer.
        // A private look may have replaced this peer's slot with a manifest
        // slot, while other peers still hold the shuffled position.
        let (slot, commitment) = match (card.public_slot, card.public_commitment.as_ref()) {
            (Some(slot), Some(commitment)) if !commitment.is_empty() => (slot, commitment),
            _ => (card.slot, &card.commitment),
        };
        requirement.id = format!("public_open:{}:{}:{}:{}",
            requirement.owner, requirement.zone, slot, card.object_id.0);
        requirement.slot = Some(slot);
        requirement.commitment = Some(commitment.clone());
        requirement.public_slot = card.public_slot;
        requirement.public_commitment = card.public_commitment.clone();
        requirement.origin_slot = card.origin_slot;
        requirement.origin_commitment = card.origin_commitment.clone();
    }
}

fn push_hidden_order_update_requirement(
    requirements: &mut Vec<CryptoRequirementView>,
    seen: &mut HashSet<String>,
    player: PlayerId,
    before_order: &[ObjectId],
    after_order: &[ObjectId],
    reason: &str,
) {
    if before_order == after_order || before_order.len() != after_order.len() {
        return;
    }
    let before_ids: Vec<u64> = before_order.iter().map(|id| id.0).collect();
    let after_ids: Vec<u64> = after_order.iter().map(|id| id.0).collect();
    let id = format!(
        "hidden_order_update:{}:library:{}:{}",
        player.index(),
        before_ids
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join("-"),
        after_ids
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join("-")
    );
    push_requirement_unique(
        requirements,
        seen,
        CryptoRequirementView {
            timing: None,
            id,
            requirement_type: "hidden_order_update".to_string(),
            owner: player.index() as u8,
            viewer: None,
            zone: "library".to_string(),
            slot: None,
            object_id: None,
            commitment: None,
            origin_slot: None,
            origin_commitment: None,
            public_slot: None,
            public_commitment: None,
            card: None,
            visibility: None,
            reason: Some(reason.to_string()),
            count: Some(after_order.len().min(u16::MAX as usize) as u16),
            from: None,
            to: None,
            input_commitments: None,
            before_order: Some(before_ids),
            after_order: Some(after_ids),
            random_count_before: None,
            random_count_after: None,
            owner_blind: false,
        },
    );
}

fn library_relative_order_changed(before: &[ObjectId], after: &[ObjectId]) -> bool {
    let after_set: HashSet<_> = after.iter().copied().collect();
    let before_common: Vec<_> = before
        .iter()
        .copied()
        .filter(|id| after_set.contains(id))
        .collect();
    let before_set: HashSet<_> = before.iter().copied().collect();
    let after_common: Vec<_> = after
        .iter()
        .copied()
        .filter(|id| before_set.contains(id))
        .collect();
    before_common.len() > 1 && before_common != after_common
}

fn hidden_keys_for_order(
    state: &CryptoAuditState,
    order: &[ObjectId],
) -> HashSet<(u8, u16, String)> {
    order
        .iter()
        .filter_map(|id| state.hidden_by_id.get(id).map(hidden_audit_key))
        .collect()
}

fn changed_hidden_hand_cards_after_shuffle(
    player: PlayerId,
    before: &CryptoAuditState,
    after: &CryptoAuditState,
) -> Vec<ObjectId> {
    let mut drawn = Vec::new();
    let Some(after_hand) = after.hands.get(&player) else {
        return drawn;
    };
    for &object_id in after_hand {
        let Some(after_card) = after.hidden_by_id.get(&object_id) else {
            continue;
        };
        if after_card.owner != player || after_card.zone != Zone::Hand {
            continue;
        }
        if before
            .hidden_by_id
            .get(&object_id)
            .is_some_and(|card| card.owner == player && card.zone == Zone::Hand)
        {
            continue;
        }
        let Some(before_card) = before.hidden_by_key.get(&hidden_audit_key(after_card)) else {
            continue;
        };
        if before_card.owner == player
            && (before_card.zone == Zone::Library || before_card.object_id != after_card.object_id)
        {
            drawn.push(object_id);
        }
    }
    drawn.reverse();
    drawn
}

fn effective_after_shuffle_order(
    player: PlayerId,
    before: &CryptoAuditState,
    after: &CryptoAuditState,
) -> Vec<ObjectId> {
    let mut order = after.libraries.get(&player).cloned().unwrap_or_default();
    order.extend(changed_hidden_hand_cards_after_shuffle(
        player, before, after,
    ));
    order
}

fn object_order_has_unique_ids(order: &[ObjectId]) -> bool {
    let mut seen = HashSet::new();
    order.iter().copied().all(|id| seen.insert(id))
}

fn remap_journaled_after_shuffle_order(
    before: &CryptoAuditState,
    after: &CryptoAuditState,
    after_order: &[ObjectId],
) -> Vec<ObjectId> {
    after_order
        .iter()
        .copied()
        .map(|id| {
            let key = after
                .hidden_by_id
                .get(&id)
                .or_else(|| before.hidden_by_id.get(&id))
                .map(hidden_audit_key);
            key.and_then(|key| after.hidden_by_key.get(&key).map(|card| card.object_id))
                .or_else(|| {
                    before
                        .stable_by_id
                        .get(&id)
                        .and_then(|stable_id| after.id_by_stable.get(stable_id).copied())
                })
                .unwrap_or(id)
        })
        .collect()
}

fn normalized_after_shuffle_order(
    player: PlayerId,
    before: &CryptoAuditState,
    after: &CryptoAuditState,
    after_order: &[ObjectId],
) -> Vec<ObjectId> {
    let remapped = remap_journaled_after_shuffle_order(before, after, after_order);
    let effective = effective_after_shuffle_order(player, before, after);
    if remapped.is_empty() || !object_order_has_unique_ids(&remapped) {
        return effective;
    }
    remapped
}

fn effective_before_shuffle_order(
    player: PlayerId,
    before: &CryptoAuditState,
    after: &CryptoAuditState,
    after_order: &[ObjectId],
) -> Vec<ObjectId> {
    let after_keys = hidden_keys_for_order(after, after_order);
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    let mut append_matching = |ids: Option<&Vec<ObjectId>>, order: &mut Vec<ObjectId>| {
        let Some(ids) = ids else {
            return;
        };
        for &id in ids {
            let Some(card) = before.hidden_by_id.get(&id) else {
                continue;
            };
            if card.owner == player
                && after_keys.contains(&hidden_audit_key(card))
                && seen.insert(id)
            {
                order.push(id);
            }
        }
    };
    append_matching(before.libraries.get(&player), &mut order);
    append_matching(before.hands.get(&player), &mut order);
    let mut remaining: Vec<_> = before
        .hidden_by_id
        .iter()
        .filter_map(|(&id, card)| {
            (card.owner == player && after_keys.contains(&hidden_audit_key(card))).then_some(id)
        })
        .collect();
    remaining.sort_by_key(|id| id.0);
    append_matching(Some(&remaining), &mut order);
    order
}

impl WasmGame {
    fn capture_crypto_audit_state(&self) -> CryptoAuditState {
        self.capture_crypto_audit_state_for(
            self.pending_decision_game.as_deref().unwrap_or(&self.game),
        )
    }

    fn capture_crypto_audit_state_for(&self, game: &GameState) -> CryptoAuditState {
        let mut state = CryptoAuditState {
            random_count: game.irreversible_random_count(),
            operation_checkpoint: game.crypto_audit_checkpoint(),
            ..CryptoAuditState::default()
        };
        // Sorted so a (owner, slot, commitment) key collision in
        // `hidden_by_key` resolves identically on every peer.
        let mut hidden_entries: Vec<_> = game.hidden_card_entries().collect();
        hidden_entries.sort_unstable_by_key(|(object_id, _)| **object_id);
        for (&object_id, info) in hidden_entries {
            let Some((object, zone)) = game.hidden_card_physical_object(object_id) else {
                continue;
            };
            let card = HiddenAuditCard {
                object_id,
                owner: info.owner,
                zone,
                slot: info.slot,
                commitment: info.commitment.clone(),
                origin_slot: info.origin_slot,
                origin_commitment: info.origin_commitment.clone(),
                public_slot: info.public_slot,
                public_commitment: info.public_commitment.clone(),
                card: object.card
                    .and_then(|card_id| self.registry.get_by_id(card_id))
                    .map(|definition| definition.card.name.clone()),
                face_down: game.physical_card_is_face_down(object_id),
                foretold: game.is_foretold(object_id),
            };
            if card.zone == Zone::Hand {
                for viewer in game.private_information_viewers_for(card.owner, Zone::Hand) {
                    state.inspectable_faces.insert((object.stable_id, card.zone, viewer));
                }
            } else if card.face_down && matches!(card.zone, Zone::Stack | Zone::Battlefield) {
                for player in &game.players {
                    if game.physical_card_viewable_by(object_id, player.id) {
                        state.inspectable_faces.insert((object.stable_id, card.zone, player.id));
                    }
                }
            }
            state
                .hidden_by_key
                .insert(hidden_audit_key(&card), card.clone());
            state.hidden_by_id.insert(object_id, card);
        }
        for player in &game.players {
            state.libraries.insert(player.id, player.library.to_vec());
            state.hands.insert(player.id, player.hand.to_vec());
            for &object_id in player.library.iter().chain(player.hand.iter()) {
                if let Some(object) = game.object(object_id) {
                    state.stable_by_id.insert(object_id, object.stable_id);
                    state.id_by_stable.insert(object.stable_id, object_id);
                }
            }
        }
        state
    }

    fn update_crypto_requirements_from(&mut self, before: CryptoAuditState) {
        let audit_game = self.pending_decision_game.as_deref().unwrap_or(&self.game);
        let after = self.capture_crypto_audit_state_for(audit_game);
        let mut requirements = if self.previewing_crypto_requirements {
            self.last_crypto_requirements.iter().filter(|requirement| requirement.reason.as_deref() == Some(PRIVATE_COST_SOURCE_OPENING_REASON)).cloned().collect::<Vec<_>>()
        } else { Vec::new() };
        let mut seen = requirements.iter().map(|requirement|requirement.id.clone()).collect::<HashSet<_>>();
        let operations = audit_game.crypto_audit_operations_since(before.operation_checkpoint);
        let mut journaled_shuffle_players = HashSet::new();
        let mut journaled_random_delta = 0u64;

        for operation in operations {
            match operation {
                HiddenInfoOperation::HiddenMove {
                    owner,
                    old_object_id,
                    new_object_id,
                    from,
                    slot,
                    commitment,
                    ..
                } => {
                    let key = (owner.index() as u8, slot, commitment.clone());
                    let before_card = before
                        .hidden_by_id
                        .get(&old_object_id)
                        .or_else(|| before.hidden_by_key.get(&key));
                    let after_card = after
                        .hidden_by_id
                        .get(&new_object_id)
                        .or_else(|| after.hidden_by_key.get(&key));
                    if let Some(after_card) = after_card {
                        // A verified shuffle creates anonymous objects during
                        // this command. Their subsequent draw/mill still needs
                        // an opening even though no pre-command object existed.
                        let intermediate_before = HiddenAuditCard {
                            object_id: old_object_id,
                            zone: from,
                            ..after_card.clone()
                        };
                        let before_card = before_card.unwrap_or(&intermediate_before);
                        push_hidden_move_requirements(
                            &mut requirements,
                            &mut seen,
                            before_card,
                            after_card,
                            "hidden object moved between zones",
                        );
                    }
                }
                HiddenInfoOperation::LibraryShuffle {
                    player,
                    input_commitments,
                    before_order,
                    after_order,
                    random_count_before,
                    random_count_after,
                } => {
                    journaled_shuffle_players.insert(player);
                    journaled_random_delta = journaled_random_delta
                        .saturating_add(random_count_after.saturating_sub(random_count_before));
                    let mut after_shuffle_order =
                        normalized_after_shuffle_order(player, &before, &after, &after_order);
                    if after_shuffle_order.is_empty() {
                        after_shuffle_order = after_order;
                    }
                    if !object_order_has_unique_ids(&after_shuffle_order) {
                        continue;
                    }
                    let mut before_shuffle_order = effective_before_shuffle_order(
                        player, &before, &after, &after_shuffle_order,
                    );
                    if before_shuffle_order.len() != after_shuffle_order.len() {
                        before_shuffle_order = before_order;
                    }
                    if before_shuffle_order.len() <= 1
                        || before_shuffle_order.len() != after_shuffle_order.len()
                    {
                        continue;
                    }
                    let library_prefix_count = after
                        .libraries
                        .get(&player)
                        .map(|order| order.len())
                        .unwrap_or(after_shuffle_order.len())
                        .min(after_shuffle_order.len());
                    push_requirement_unique(
                        &mut requirements,
                        &mut seen,
                        CryptoRequirementView {
                            timing: None,
                            id: format!(
                                "verifiable_shuffle:{}:library:{}:{}",
                                player.index(),
                                random_count_before,
                                random_count_after
                            ),
                            requirement_type: "verifiable_shuffle".to_string(),
                            owner: player.index() as u8,
                            viewer: None,
                            zone: "library".to_string(),
                            slot: None,
                            object_id: None,
                            commitment: None,
                            origin_slot: None,
                            origin_commitment: None,
                            public_slot: None,
                            public_commitment: None,
                            card: None,
                            visibility: None,
                            reason: Some("library shuffled".to_string()),
                            count: Some(library_prefix_count.min(u16::MAX as usize) as u16),
                            from: None,
                            to: None,
                            input_commitments: Some(input_commitments),
                            before_order: Some(
                                before_shuffle_order.iter().map(|id| id.0).collect(),
                            ),
                            after_order: Some(after_shuffle_order.iter().map(|id| id.0).collect()),
                            random_count_before: Some(random_count_before),
                            random_count_after: Some(random_count_after),
                            owner_blind: false,
                        },
                    );
                }
                HiddenInfoOperation::LibraryReorder {
                    player,
                    before_order,
                    after_order,
                    reason,
                } => {
                    push_hidden_order_update_requirement(
                        &mut requirements,
                        &mut seen,
                        player,
                        &before_order,
                        &after_order,
                        &reason,
                    );
                }
                HiddenInfoOperation::FairRandom {
                    random_count_before,
                    random_count_after,
                    reason,
                } => {
                    let delta = random_count_after.saturating_sub(random_count_before);
                    journaled_random_delta = journaled_random_delta.saturating_add(delta);
                    if delta == 0 {
                        continue;
                    }
                    let owner = audit_game.turn
                        .priority_player
                        .unwrap_or(audit_game.turn.active_player);
                    push_requirement_unique(
                        &mut requirements,
                        &mut seen,
                        CryptoRequirementView {
                            timing: None,
                            id: format!(
                                "fair_random:{}:{}:{}",
                                owner.index(),
                                random_count_before,
                                random_count_after
                            ),
                            requirement_type: "fair_random".to_string(),
                            owner: owner.index() as u8,
                            viewer: None,
                            zone: "game".to_string(),
                            slot: None,
                            object_id: None,
                            commitment: None,
                            origin_slot: None,
                            origin_commitment: None,
                            public_slot: None,
                            public_commitment: None,
                            card: None,
                            visibility: None,
                            reason: Some(reason),
                            count: Some(delta.min(u16::MAX as u64) as u16),
                            from: None,
                            to: None,
                            input_commitments: None,
                            before_order: None,
                            after_order: None,
                            random_count_before: Some(random_count_before),
                            random_count_after: Some(random_count_after),
                            owner_blind: false,
                        },
                    );
                }
            }
        }

        for before_card in before.hidden_by_id.values() {
            let after_card = after
                .hidden_by_id
                .get(&before_card.object_id)
                .or_else(|| after.hidden_by_key.get(&hidden_audit_key(before_card)));

            if let Some(after_card) = after_card {
                if before_card.zone != after_card.zone {
                    push_hidden_move_requirements(
                        &mut requirements,
                        &mut seen,
                        before_card,
                        after_card,
                        "hidden object moved between zones (snapshot fallback)",
                    );
                }
                continue;
            }

            if let Some(object) = audit_game.object(before_card.object_id)
                && object.card.is_some()
            {
                let mut opened = before_card.clone();
                opened.card = Some(object.name.to_string());
                let is_public = !object.zone.is_hidden();
                push_requirement_unique(
                    &mut requirements,
                    &mut seen,
                    CryptoRequirementView::hidden_open(
                        if is_public {
                            "public_open"
                        } else {
                            "private_open"
                        },
                        &opened,
                        (!is_public).then_some(opened.owner),
                        if is_public { "public" } else { "owner_only" },
                        "hidden card identity became known",
                    ),
                );
            }
        }

        let mut audit_views = self.active_audit_viewed_cards.clone();
        if audit_views.is_empty()
            && let Some(view) = self.active_viewed_cards.as_ref()
        {
            audit_views.push(view.clone());
        }
        append_static_visibility_views(audit_game, &mut audit_views, self.static_library_top_visibility_window());

        append_new_face_down_views(audit_game, &before, &after, &mut audit_views);
        for view in audit_views {
            let count = view.cards.len().min(u16::MAX as usize) as u16;
            // Library peeks are owner-blind by construction (the frontend
            // routes them by zone). For other face-down cards, ownership
            // alone does not let a player look at the face (CR 708.5).
            let owner_blind = !view.public
                && view.viewer != view.subject
                && matches!(view.zone, Zone::Exile | Zone::Stack | Zone::Battlefield)
                && view.cards.iter().enumerate().any(|(index, &object_id)| {
                    let resolved = view.resolved_object_id(audit_game, index, object_id);
                    !hidden_object_viewable_by_player(audit_game, resolved, view.subject)
                });
            let view_requirement = CryptoRequirementView {
                timing: None,
                id: format!(
                    "{}_view:{}:{}:{}:{}",
                    if view.public { "public" } else { "private" },
                    view.viewer.index(),
                    view.subject.index(),
                    zone_crypto_kind(view.zone),
                    count
                ),
                requirement_type: if view.public {
                    "public_view_window".to_string()
                } else {
                    "private_view_window".to_string()
                },
                owner: view.subject.index() as u8,
                viewer: Some(view.viewer.index() as u8),
                zone: zone_crypto_kind(view.zone).to_string(),
                slot: None,
                object_id: None,
                commitment: None,
                origin_slot: None,
                origin_commitment: None,
                public_slot: None,
                public_commitment: None,
                card: None,
                visibility: Some(if view.public { "public" } else { "viewer" }.to_string()),
                reason: Some(view.description.clone()),
                count: Some(count),
                from: None,
                to: None,
                input_commitments: None,
                before_order: None,
                after_order: None,
                random_count_before: None,
                random_count_after: None,
                owner_blind,
            };
            push_requirement_unique(&mut requirements, &mut seen, view_requirement);

            for (index, &object_id) in view.cards.iter().enumerate() {
                let resolved_object_id = view.resolved_object_id(audit_game, index, object_id);
                let Some(card) = after
                    .hidden_by_id
                    .get(&resolved_object_id)
                    .or_else(|| after.hidden_by_id.get(&object_id))
                    .or_else(|| before.hidden_by_id.get(&resolved_object_id))
                    .or_else(|| before.hidden_by_id.get(&object_id))
                else {
                    continue;
                };
                let mut opening = CryptoRequirementView::hidden_open(
                    if view.public {
                        "public_open"
                    } else {
                        "private_open"
                    },
                    card,
                    (!view.public).then_some(view.viewer),
                    if view.public { "public" } else { "viewer" },
                    &view.description,
                );
                // One producer per view: the window's proof lists the
                // openings the same seat built.
                opening.owner_blind = owner_blind;
                push_requirement_unique(&mut requirements, &mut seen, opening);
            }
        }

        let mut shuffle_requirements = 0u64;
        for (player, before_order) in &before.libraries {
            if journaled_shuffle_players.contains(player) {
                continue;
            }
            let Some(after_library_order) = after.libraries.get(player) else {
                continue;
            };
            if after.random_count <= before.random_count {
                continue;
            }
            if !library_relative_order_changed(before_order, after_library_order) {
                continue;
            }
            let after_shuffle_order = effective_after_shuffle_order(*player, &before, &after);
            let before_shuffle_order =
                effective_before_shuffle_order(*player, &before, &after, &after_shuffle_order);
            shuffle_requirements = shuffle_requirements.saturating_add(1);
            push_requirement_unique(
                &mut requirements,
                &mut seen,
                CryptoRequirementView {
                    timing: None,
                    id: format!("verifiable_shuffle:{}:library", player.index()),
                    requirement_type: "verifiable_shuffle".to_string(),
                    owner: player.index() as u8,
                    viewer: None,
                    zone: "library".to_string(),
                    slot: None,
                    object_id: None,
                    commitment: None,
                    origin_slot: None,
                    origin_commitment: None,
                    public_slot: None,
                    public_commitment: None,
                    card: None,
                    visibility: None,
                    reason: Some("library order changed (snapshot fallback)".to_string()),
                    count: Some(after_library_order.len().min(u16::MAX as usize) as u16),
                    from: None,
                    to: None,
                    input_commitments: None,
                    before_order: Some(before_shuffle_order.iter().map(|id| id.0).collect()),
                    after_order: Some(after_shuffle_order.iter().map(|id| id.0).collect()),
                    random_count_before: Some(before.random_count),
                    random_count_after: Some(after.random_count),
                    owner_blind: false,
                },
            );
        }

        let random_delta = after
            .random_count
            .saturating_sub(before.random_count)
            .saturating_sub(journaled_random_delta);
        if random_delta > shuffle_requirements {
            let owner = self
                .game
                .turn
                .priority_player
                .unwrap_or(self.game.turn.active_player);
            push_requirement_unique(
                &mut requirements,
                &mut seen,
                CryptoRequirementView {
                    timing: None,
                    id: format!("fair_random:{}:{}", owner.index(), after.random_count),
                    requirement_type: "fair_random".to_string(),
                    owner: owner.index() as u8,
                    viewer: None,
                    zone: "game".to_string(),
                    slot: None,
                    object_id: None,
                    commitment: None,
                    origin_slot: None,
                    origin_commitment: None,
                    public_slot: None,
                    public_commitment: None,
                    card: None,
                    visibility: None,
                    reason: Some("runtime consumed irreversible random output".to_string()),
                    count: Some((random_delta - shuffle_requirements).min(u16::MAX as u64) as u16),
                    from: None,
                    to: None,
                    input_commitments: None,
                    before_order: None,
                    after_order: None,
                    random_count_before: Some(before.random_count),
                    random_count_after: Some(after.random_count),
                    owner_blind: false,
                },
            );
        }

        self.last_crypto_requirements = requirements;
    }
}

fn normalize_stack_display_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn is_trigger_display_line(line: &str) -> bool {
    let normalized = line.trim().to_ascii_lowercase();
    normalized.starts_with("when ")
        || normalized.starts_with("whenever ")
        || normalized.starts_with("at the beginning ")
}

fn is_activated_display_line(line: &str) -> bool {
    line.contains(':')
}

fn first_matching_stack_line(lines: &[String], wants_triggered: bool) -> Option<String> {
    let matcher = if wants_triggered {
        is_trigger_display_line as fn(&str) -> bool
    } else {
        is_activated_display_line as fn(&str) -> bool
    };
    lines
        .iter()
        .find(|line| matcher(line))
        .and_then(|line| normalize_stack_display_text(line))
}

fn stack_display_lines_from_abilities(
    abilities: &[ironsmith::ability::Ability],
    wants_triggered: bool,
) -> Vec<String> {
    abilities
        .iter()
        .filter_map(|ability| match (&ability.kind, wants_triggered) {
            (ironsmith::ability::AbilityKind::Triggered(triggered), true) => {
                let trigger = triggered.trigger.display();
                let effects = ironsmith::runtime_display::compile_effect_list(&triggered.effects);
                if effects.trim().is_empty() {
                    Some(trigger)
                } else {
                    Some(format!("{trigger}: {effects}"))
                }
            }
            (ironsmith::ability::AbilityKind::Activated(_), false) => {
                let text = ironsmith::runtime_display::ability_surface_text(ability);
                if text.trim().is_empty() {
                    Some("Activated ability".to_string())
                } else {
                    Some(text)
                }
            }
            _ => None,
        })
        .collect()
}

fn fallback_stack_entry_ability_text(
    entry: &ironsmith::game_state::StackEntry,
    obj: Option<&ironsmith::object::Object>,
) -> Option<String> {
    let wants_triggered = entry.triggering_event.is_some();

    if let Some(source_obj) = obj {
        let compiled_lines =
            ironsmith::runtime_display::compiled_text_lines(&source_obj.to_card_definition());
        if let Some(text) = first_matching_stack_line(&compiled_lines, wants_triggered) {
            return Some(text);
        }

        let oracle_lines: Vec<String> = source_obj
            .compiled_card_text
            .lines()
            .filter_map(normalize_stack_display_text)
            .collect();
        if let Some(text) = first_matching_stack_line(&oracle_lines, wants_triggered) {
            return Some(text);
        }
    }

    let snapshot_ability_texts: Vec<String> = entry
        .source_snapshot
        .as_ref()
        .into_iter()
        .flat_map(|snapshot| {
            stack_display_lines_from_abilities(&snapshot.abilities, wants_triggered)
        })
        .collect();
    first_matching_stack_line(&snapshot_ability_texts, wants_triggered)
}

fn stack_entry_ability_text(
    game: &ironsmith::game_state::GameState,
    entry: &ironsmith::game_state::StackEntry,
    obj: Option<&ironsmith::object::Object>,
) -> Option<String> {
    // An unmatched delayed/generated ability owns its effects; another
    // ability of the same source is not a description of this stack entry.
    // Its written text, or the card sentence that scheduled it, reads better
    // than a phrase built from the effects' names.
    entry
        .ability_effects
        .as_ref()
        .map(|effects| {
            ironsmith::runtime_display::effect_sentences::unprinted_ability_text(
                game,
                obj.map_or(entry.object_id, |object| object.id),
                entry.source_snapshot.as_ref(),
                effects,
            )
            .unwrap_or_else(|| {
                ironsmith::runtime_display::compile_effect_list(effects.flattened_default_effects())
            })
        })
        .and_then(|text| normalize_stack_display_text(&text))
        .or_else(|| fallback_stack_entry_ability_text(entry, obj))
}

#[derive(Debug, Clone, Serialize)]
struct ActionView {
    index: usize,
    label: String,
    kind: String,
    object_id: Option<u64>,
    ability_index: Option<usize>,
    /// None means affordability cannot be determined before making choices.
    #[serde(skip_serializing_if = "Option::is_none")]
    mana_payment_available: Option<bool>,
    /// Timing-legal announcements remain clickable while payment is unproven.
    #[serde(skip_serializing_if = "Option::is_none")]
    payment_proven: Option<bool>,
    /// Offered with its payment search abandoned: neither found nor ruled out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    payment_unknown: bool,
    from_zone: Option<String>,
    to_zone: Option<String>,
    drag_requires_targets: bool,
    drag_requires_modes: bool,
    action_ref: PriorityActionRef,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum PriorityActionRef {
    PassPriority,
    /// The engine's own CR 732.2 repeat action. The browser session runs
    /// detection only, so this is never offered there.
    ShortcutLoop,
    KeepOpeningHand,
    TakeMulligan,
    ChoosePregameTeammate { player: u8 },
    ContinuePregame,
    BeginGame,
    UsePregameAction {
        card_id: u64,
        ability_index: usize,
    },
    OpenExiledCardForPlay {
        card_id: u64,
        incarnation: Option<u64>,
        permission: GrantSelectionRef,
    },
    CastExiledCardFaceDown {
        card_id: u64,
        incarnation: Option<u64>,
        permission: GrantSelectionRef,
    },
    CastSpell {
        spell_id: u64,
        from_zone: String,
        casting_method: CastingMethodRef,
    },
    ActivateAbility {
        source: u64,
        ability_index: usize,
    },
    PlayLand {
        land_id: u64,
        /// CR 712.12: play a land//land modal DFC as its back face.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        back_face: bool,
    },
    ActivateManaAbility {
        source: u64,
        ability_index: usize,
    },
    UntapLand {
        stable_id: u64,
    },
    TurnFaceUp {
        creature_id: u64,
        method: String,
    },
    SpecialAction {
        action: SpecialActionRef,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct PrivateCostReservationRef {
    actor: u8,
    source_stable_id: u64,
    hidden_incarnation: Option<u64>,
    cost: serde_json::Value,
    #[serde(default, skip_serializing_if="Option::is_none")]
    grant_identity: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum SpecialActionRef {
    PlayLand {
        card_id: u64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        back_face: bool,
    },
    TurnFaceUp {
        permanent_id: u64,
        method: String,
    },
    Suspend {
        card_id: u64,
    },
    Foretell {
        card_id: u64,
    },
    Plot {
        card_id: u64,
    },
    PlotGranted {
        card_id: u64,
    },
    ActivateManaAbility {
        permanent_id: u64,
        ability_index: usize,
    },
    UnlockRoomDoor {
        room_id: u64,
        /// "current" when unlocking the Room's own half while both doors are
        /// locked (CR 709.5d); absent for the linked (other) door, which keeps
        /// older action refs valid.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        door: Option<String>,
    },
    RollPlanarDie,
    TurnConspiracyFaceUp {
        conspiracy_id: u64,
    },
    Companion {
        card_id: u64,
    },
    IgnoreAttachedRestriction {
        source_id: u64,
        ability_index: usize,
    },
    IgnoreSourceEffect {
        source_id: u64,
        ability_index: usize,
    },
    PerformIntrinsicAction {
        source_id: u64,
        ability_index: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost_reservation: Option<PrivateCostReservationRef>,
    },
    PayDelayedTrigger {
        delayed_trigger_index: usize,
    },
    PerformRepeatableManaPaymentAction {
        action_index: usize,
    },
    DiscardFromHand {
        card_id: u64,
    },
    PrepareExile { card_id: u64, method_index: usize, preparation: ironsmith::alternative_cast::ExilePreparation,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost_reservation: Option<PrivateCostReservationRef>,
    },
    PrepareGrantedExile { card_id: u64, grant: GrantSelectionRef, preparation: ironsmith::alternative_cast::ExilePreparation,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost_reservation: Option<PrivateCostReservationRef>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct GrantSelectionRef {
    source: u64,
    index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum CastingMethodRef {
    Normal,
    /// Cast face down. `face_down_kind` is the public cast kind ("morph",
    /// "megamorph", "disguise"): peers that hold only a hidden-card
    /// placeholder replay the cast from it without learning the card, and
    /// check it against the card once it is opened. It is ignored when the
    /// ref is matched against the engine's legal actions.
    ///
    /// `face_down_permission_source` is set with `face_down_kind:
    /// "permission"`: the public source of the effect permission the card is
    /// cast face down through (no printed morph, megamorph, or disguise).
    /// Peers accept the cast while that permission applies and check its
    /// filter once the card opens.
    FaceDown {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face_down_kind: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face_down_permission_source: Option<u64>,
    },
    SplitOtherHalf,
    Fuse,
    Alternative {
        index: usize,
    },
    GrantedEscape {
        source: u64,
        exile_count: u32,
    },
    GrantedFlashback,
    PlayFrom {
        source: u64,
        zone: String,
        use_alternative: Option<usize>,
    },
    SplitOtherHalfPlayFrom {
        source: u64,
        zone: String,
        use_alternative: Option<usize>,
    },
    FaceDownPlayFrom {
        source: u64,
        zone: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face_down_kind: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face_down_permission_source: Option<u64>,
    },
    AlternativePrice {
        origin: Box<CastingMethodRef>,
        origin_permission: Option<GrantSelectionRef>,
        price: GrantSelectionRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prototype: Option<usize>,
    },
    /// Public menu selector only. Resolution selects the complete native
    /// action from the checked menu; this never carries a private identity.
    ExactPermission {
        origin: Box<CastingMethodRef>,
        permission: GrantSelectionRef,
    },
}

impl CastingMethodRef {
    fn origin_method(&self) -> &Self {
        match self {
            Self::AlternativePrice { origin, .. } | Self::ExactPermission { origin, .. } => {
                origin.origin_method()
            }
            _ => self,
        }
    }

    fn origin_method_mut(&mut self) -> &mut Self {
        match self {
            Self::AlternativePrice { origin, .. } | Self::ExactPermission { origin, .. } => {
                origin.origin_method_mut()
            }
            _ => self,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct OptionView {
    automation_identity: Option<String>,
    index: usize,
    description: String,
    legal: bool,
    repeatable: bool,
    point_cost: u32,
    max_count: Option<u32>,
    object_id: Option<u64>,
    object_controller: Option<u8>,
    related_object_ids: Option<Vec<u64>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct HiddenObjectRef {
    owner: Option<u8>,
    zone: Option<String>,
    slot: Option<u16>,
    commitment: Option<String>,
    public_slot: Option<u16>,
    public_commitment: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ObjectChoiceView {
    id: u64,
    name: String,
    legal: bool,
    object_controller: Option<u8>,
    selection_identity: String,
    reveal_policy: String,
    stable_id: Option<u64>,
    hidden_ref: Option<HiddenObjectRef>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum TargetChoiceView {
    Player { player: u8, name: String },
    Object { object: u64, name: String },
}

#[derive(Debug, Clone, Serialize)]
struct TargetRequirementView {
    description: String,
    min_targets: usize,
    max_targets: Option<usize>,
    additional_target_budget: usize,
    legal_targets: Vec<TargetChoiceView>,
    // Reference the presented candidates by index. Never expose underlying
    // object IDs for hidden cards through targeting constraints.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    legal_target_sets: Vec<Vec<usize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    distinct_player_group: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pair_constraint: Option<TargetPairView>,
}

#[derive(Debug, Clone, Serialize)]
struct TargetPairView {
    prior_requirement: usize,
    allowed_pairs: Vec<(usize, usize)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum AttackTargetView {
    Player {
        player: u8,
        name: String,
    },
    Planeswalker {
        object: u64,
        name: String,
    },
    Battle {
        object: u64,
        name: String,
    },
    /// CR 506.4c: attacking nothing (never offered as a declarable target).
    Nothing {
        name: String,
    },
}

#[derive(Debug, Clone, Serialize)]
struct AttackerOptionView {
    creature: u64,
    creature_name: String,
    valid_targets: Vec<AttackTargetView>,
    must_attack: bool,
}

#[derive(Debug, Clone, Serialize)]
struct BlockerChoiceView {
    id: u64,
    name: String,
}

#[derive(Debug, Clone, Serialize)]
struct BlockerOptionView {
    attacker: u64,
    attacker_name: String,
    valid_blockers: Vec<BlockerChoiceView>,
    min_blockers: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ObjectSelectionAlternativeView {
    pub description: String,
    pub min: usize,
    pub max: usize,
    /// Indices into the rendered candidate array, including redacted candidates.
    pub candidate_indices: Vec<usize>,
}

#[derive(Debug, Clone, Serialize)]
struct ChoiceStepView {
    current: usize,
    total: usize,
    text: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum DecisionView {
    Priority {
        analysis_complete: bool,
        /// None until the payment analysis can settle "I can act" stops.
        can_act: Option<bool>,
        player: u8,
        actions: Vec<ActionView>,
    },
    TextInput {
        player: u8,
        description: String,
        placeholder: Option<String>,
        value: Option<String>,
        require_known_value: bool,
        source_id: Option<u64>,
        source_name: Option<String>,
        context_text: Option<String>,
        consequence_text: Option<String>,
        reason: Option<String>,
    },
    Number {
        player: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        choice_step: Option<ChoiceStepView>,
        description: String,
        min: u32,
        max: u32,
        is_x_value: bool,
        source_id: Option<u64>,
        source_name: Option<String>,
        context_text: Option<String>,
        consequence_text: Option<String>,
        reason: Option<String>,
    },
    SelectOptions {
        choice_kind: &'static str,
        player: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        choice_step: Option<ChoiceStepView>,
        description: String,
        min: usize,
        max: usize,
        options: Vec<OptionView>,
        source_id: Option<u64>,
        source_name: Option<String>,
        context_text: Option<String>,
        consequence_text: Option<String>,
        reason: Option<String>,
    },
    SelectCounters {
        player: u8,
        description: String,
        min_total: String,
        max_total: String,
        options: Vec<OptionView>,
        source_id: Option<u64>,
        source_name: Option<String>,
        context_text: Option<String>,
        consequence_text: Option<String>,
        reason: Option<String>,
    },
    SelectObjects {
        player: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        choice_step: Option<ChoiceStepView>,
        description: String,
        min: usize,
        max: Option<usize>,
        allow_partial_completion: bool,
        automatic_public_reveal: bool,
        /// Optional owner gate (closed decklists) and, for its chooser only,
        /// the candidates that could qualify: an empty list lets the owner
        /// client decline without asking.
        #[serde(skip_serializing_if = "Option::is_none")]
        private_gate: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        private_gate_qualifying: Option<Vec<u64>>,
        selection_alternatives: Vec<ObjectSelectionAlternativeView>,
        selection_identity: String,
        reveal_policy: String,
        candidates: Vec<ObjectChoiceView>,
        source_id: Option<u64>,
        source_name: Option<String>,
        context_text: Option<String>,
        consequence_text: Option<String>,
        reason: Option<String>,
    },
    Targets {
        player: u8,
        context: String,
        requirements: Vec<TargetRequirementView>,
        source_id: Option<u64>,
        source_name: Option<String>,
        context_text: Option<String>,
        consequence_text: Option<String>,
        reason: Option<String>,
    },
    Attackers {
        player: u8,
        attacker_options: Vec<AttackerOptionView>,
    },
    Blockers {
        player: u8,
        blocker_options: Vec<BlockerOptionView>,
    },
    ManaPayment {
        player: u8,
        source_id: u64,
        subject: String,
        plan_id: String,
        request_hash: String,
    },
}

fn selection_reveal_policy_name(policy: SelectionRevealPolicy) -> String {
    policy.as_str().to_string()
}

fn selection_identity_name(identity: SelectionIdentity) -> String {
    identity.as_str().to_string()
}

/// The chooser's candidates that could qualify for an optional private
/// reveal gate, judged from identities only the chooser's engine holds. A
/// placeholder, or a grant that could make any card qualify, counts as
/// qualifying, so an empty list proves the reveal is pointless.
fn private_gate_qualifying(
    game: &GameState,
    gate: ironsmith::decisions::context::PrivateRevealGate,
    objects: &ironsmith::decisions::context::SelectObjectsContext,
) -> Vec<u64> {
    use ironsmith::decisions::context::PrivateRevealGate;
    let grant = game.private_reveal_gate_grant_may_apply(gate, objects.player);
    objects
        .candidates
        .iter()
        .filter(|candidate| {
            grant || game.is_hidden_card_placeholder(candidate.id)
                || game
                    .object(candidate.id)
                    .and_then(|object| object.card)
                    .and_then(|card| game.retained_card_definition(card))
                    .is_none_or(|definition| match gate {
                        PrivateRevealGate::Miracle => {
                            wasm_game_impl::card_definition_may_trigger_when_drawn(definition)
                        }
                        PrivateRevealGate::HandEventCast => {
                            wasm_game_impl::card_definition_has_hand_event_reveal_cast(definition)
                        }
                    })
        })
        .map(|candidate| candidate.id.0)
        .collect()
}

fn decision_zone_name(zone: Zone) -> String {
    match zone {
        Zone::Library => "library",
        Zone::Hand => "hand",
        Zone::Battlefield => "battlefield",
        Zone::Graveyard => "graveyard",
        Zone::Exile => "exile",
        Zone::Stack => "stack",
        Zone::Command => "command",
        Zone::Ante => "ante",
        Zone::OutsideGame => "outside_game",
    }
    .to_string()
}

fn hidden_ref_for_object(game: &GameState, id: ObjectId) -> Option<HiddenObjectRef> {
    let object = game.object(id)?;
    let hidden = game.hidden_card_info(id);
    Some(HiddenObjectRef {
        owner: Some(hidden.map(|info| info.owner.0).unwrap_or(object.owner.0)),
        zone: Some(decision_zone_name(object.zone)),
        slot: hidden.map(|info| info.slot),
        commitment: hidden.map(|info| info.commitment.clone()),
        public_slot: hidden.and_then(|info| info.public_slot),
        public_commitment: hidden.and_then(|info| info.public_commitment.clone()),
    })
}

fn object_needs_hidden_reference(game: &GameState, id: ObjectId) -> bool {
    let Some(object) = game.object(id) else {
        return false;
    };
    game.hidden_card_info(id).is_some()
        || object.name.eq_ignore_ascii_case("hidden card")
        || game.is_foretold(id)
        || object.zone == Zone::OutsideGame
        || (object.zone == Zone::Exile && game.is_face_down(id))
}

fn effective_selection_identity(
    game: &GameState,
    id: ObjectId,
    requested: SelectionIdentity,
) -> SelectionIdentity {
    if game.object(id).is_none() {
        return SelectionIdentity::ObjectId;
    }
    if object_needs_hidden_reference(game, id) {
        return SelectionIdentity::HiddenReference;
    }
    requested
}

fn object_choice_view(
    game: &GameState,
    id: ObjectId,
    name: &str,
    legal: bool,
    visible: bool,
    selection_identity: SelectionIdentity,
    reveal_policy: SelectionRevealPolicy,
    redacted_id: u64,
) -> ObjectChoiceView {
    let effective_identity = effective_selection_identity(game, id, selection_identity);
    let object = game.object(id);
    ObjectChoiceView {
        id: if visible { id.0 } else { redacted_id },
        name: if visible {
            // Private openings can hydrate an object after its decision was
            // captured. Refresh only the placeholder label, and only after
            // the normal perspective visibility check has succeeded.
            if name.eq_ignore_ascii_case("hidden card") {
                object
                    .map(|object| object.name.to_string())
                    .unwrap_or_else(|| name.to_string())
            } else {
                name.to_string()
            }
        } else {
            hidden_object_label()
        },
        legal,
        object_controller: visible
            .then(|| {
                game.current_controller(id)
                    .or_else(|| object.map(|object| object.owner))
            })
            .flatten()
            .map(|controller| controller.0),
        selection_identity: selection_identity_name(effective_identity),
        reveal_policy: selection_reveal_policy_name(reveal_policy),
        stable_id: (visible && effective_identity == SelectionIdentity::StableId)
            .then(|| object.map(|object| object.stable_id.0.0))
            .flatten(),
        hidden_ref: (effective_identity == SelectionIdentity::HiddenReference)
            .then(|| hidden_ref_for_object(game, id))
            .flatten(),
    }
}

impl DecisionView {
    fn text_with_visible_hidden_cards<F>(
        game: &GameState,
        ctx: &DecisionContext,
        text: &str,
        object_visible: &F,
    ) -> String
    where
        F: Fn(ObjectId) -> bool,
    {
        if !text.contains("Hidden Card") && !text.contains("Hidden card") {
            return text.to_string();
        }

        let mut names = Vec::new();
        let mut seen = HashSet::new();
        for view in ctx.hidden_card_views() {
            for id in &view.object_ids {
                if !object_visible(*id) {
                    continue;
                }
                let Some(object) = game.object(*id) else {
                    continue;
                };
                if object.name.eq_ignore_ascii_case("hidden card") {
                    continue;
                }
                if seen.insert(object.name.clone()) {
                    names.push(object.name.clone());
                }
            }
        }

        match names.as_slice() {
            [] => text.to_string(),
            [name] => text
                .replace("Hidden Card", name)
                .replace("Hidden card", name),
            many => {
                let mut replaced = text.to_string();
                for name in many {
                    if replaced.contains("Hidden Card") {
                        replaced = replaced.replacen("Hidden Card", name, 1);
                    } else if replaced.contains("Hidden card") {
                        replaced = replaced.replacen("Hidden card", name, 1);
                    } else {
                        break;
                    }
                }
                replaced
            }
        }
    }

    fn from_context(
        game: &GameState,
        ctx: &DecisionContext,
        perspective: PlayerId,
        viewed_cards: Option<&ActiveViewedCards>,
        undo_land_stable_id: Option<u64>,
    ) -> Self {
        // Search limits and even the wording of a multi-zone prompt can depend
        // on private matches. Observers only need to know who is searching.
        let public_prompt;
        let ctx = if let DecisionContext::SelectObjects(objects) = ctx
            && objects.private_search && objects.player != perspective
            && game.controlling_player_for(objects.player) != perspective
        {
            let mut waiting = ironsmith::decisions::context::SelectObjectsContext::new(
                objects.player, objects.source, "Searching", Vec::new(), 0, None,
            );
            waiting.selection_identity = objects.selection_identity;
            waiting.reveal_policy = objects.reveal_policy;
            public_prompt = DecisionContext::SelectObjects(waiting);
            &public_prompt
        } else if let DecisionContext::SelectOptions(options) = ctx
            && options.casting_method_choice
            && options.player != perspective
            && game.controlling_player_for(options.player) != perspective
        {
            // The name, cost labels and source ID can all identify a card
            // before the caster decides whether to cast it face down.
            public_prompt = DecisionContext::SelectOptions(
                ironsmith::decisions::context::SelectOptionsContext::new(
                    options.player, None, "Choosing casting method", Vec::new(), 0, 0,
                ),
            );
            &public_prompt
        } else {
            ctx
        };
        let enriched_ctx = ironsmith::decisions::context::enrich_display_hints(game, ctx.clone());
        let ctx = &enriched_ctx;
        let decision_player_for = |player: PlayerId| game.controlling_player_for(player);
        let decision_object_visible = |id| {
            object_visible_to_perspective(game, perspective, viewed_cards, id)
                || decision_exposes_object_to_perspective(game, Some(ctx), perspective, id)
        };
        let resolve_source_name = |source: Option<ObjectId>| -> Option<String> {
            source
                .and_then(|id| game.object(id).map(|obj| (id, obj)))
                .map(|(id, obj)| {
                    if decision_object_visible(id) {
                        obj.name.to_string()
                    } else {
                        hidden_object_label()
                    }
                })
        };
        let resolve_source_id = |source: Option<ObjectId>| -> Option<u64> {
            ui_source_object_id(source.filter(|id| decision_object_visible(*id)))
        };
        let context_text = || ctx.context_text().map(str::to_string);
        let consequence_text = || ctx.consequence_text().map(str::to_string);
        // Like the candidates, a scoped instruction belongs to the chooser.
        // In particular a redacted private search never exports its prompt.
        let choice_step = |hints: &ironsmith::decisions::context::DecisionUiHints| {
            let step = hints.choice_step.as_ref()?;
            (decision_player_for(ctx.player()) == perspective).then(|| ChoiceStepView {
                current: step.current,
                total: step.total,
                text: step.text.clone(),
            })
        };
        let reason = decision_reason(ctx);

        match ctx {
            DecisionContext::ManaPayment(payment) => DecisionView::ManaPayment {
                player: decision_player_for(payment.player).0,
                source_id: payment.source.0,
                subject: payment.subject.clone(),
                plan_id: payment.plan.id.to_string(),
                request_hash: payment.plan.request_hash.to_string(),
            },
            DecisionContext::Boolean(boolean) => DecisionView::SelectOptions {
                choice_step: choice_step(&boolean.ui_hints),
                choice_kind: option_choice_kind(ctx),
                player: decision_player_for(boolean.player).0,
                description: Self::text_with_visible_hidden_cards(
                    game,
                    ctx,
                    &boolean.description,
                    &decision_object_visible,
                ),
                min: 1,
                max: 1,
                options: vec![
                    OptionView {
                        automation_identity: None,
                        index: 1,
                        description: "Yes".to_string(),
                        legal: boolean.can_accept || (boolean.private_acceptance
                            && perspective != boolean.player && perspective != decision_player_for(boolean.player)),
                        repeatable: false,
                        point_cost: 1,
                        max_count: Some(1),
                        object_id: None,
                        object_controller: None,
                        related_object_ids: None,
                    },
                    OptionView {
                        automation_identity: None,
                        index: 0,
                        description: "No".to_string(),
                        legal: true,
                        repeatable: false,
                        point_cost: 1,
                        max_count: Some(1),
                        object_id: None,
                        object_controller: None,
                        related_object_ids: None,
                    },
                ],
                source_id: resolve_source_id(boolean.source),
                source_name: resolve_source_name(boolean.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::Priority(priority) => {
                let decision_player = decision_player_for(priority.player);
                let mut actions: Vec<ActionView> = priority
                    .actions
                    .iter_with_face_up_costs()
                    .enumerate()
                    .map(|(index, (action, cost))| {
                        build_action_view(game, perspective, viewed_cards, index, action, cost)
                    })
                    .collect();
                // Publish non-mana eligibility separately from affordability.
                // Announcing an action still requires authoritative payment.
                for (view, action) in actions.iter_mut().zip(priority.actions.iter()) {
                    view.payment_proven = Some(priority.payment_proven_actions.as_ref().is_none_or(|proven| proven.contains(action)));
                    view.payment_unknown = view.payment_proven == Some(false) && priority.payment_unknown_actions.contains(action);
                }
                // Even the number of pregame abilities available describes a
                // hidden hand. Their source becomes public when one is used.
                actions.retain(|view| view.kind != "use_pregame_action" || view.object_id.is_some());
                for candidate in &priority.presentation_actions {
                    if !wasm_game_impl::may_announce_unfunded(candidate)
                        || priority.actions.iter().any(|action| action == candidate) {
                        continue;
                    }
                    let mut action = build_action_view(game, perspective, viewed_cards, actions.len(), candidate, None);
                    action.payment_proven = Some(false);
                    action.payment_unknown = priority.payment_unknown_actions.contains(candidate);
                    actions.push(action);
                }
                if decision_player == perspective
                    && let Some(stable_id) = undo_land_stable_id
                    && let Some(action) = build_untap_land_action_view(
                        game,
                        perspective,
                        viewed_cards,
                        actions.len(),
                        stable_id,
                    )
                {
                    actions.push(action);
                }
                DecisionView::Priority {
                    analysis_complete: priority.analysis_complete,
                    can_act: wasm_game_impl::priority_can_act(game, priority),
                    player: decision_player.0,
                    actions,
                }
            }
            DecisionContext::TextInput(text) => DecisionView::TextInput {
                player: decision_player_for(text.player).0,
                description: Self::text_with_visible_hidden_cards(
                    game,
                    ctx,
                    &text.description,
                    &decision_object_visible,
                ),
                placeholder: text.placeholder.clone(),
                value: text.initial_value.clone(),
                require_known_value: text.require_known_value,
                source_id: resolve_source_id(text.source),
                source_name: resolve_source_name(text.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::Number(number) => DecisionView::Number {
                choice_step: choice_step(&number.ui_hints),
                player: decision_player_for(number.player).0,
                description: Self::text_with_visible_hidden_cards(
                    game,
                    ctx,
                    &number.description,
                    &decision_object_visible,
                ),
                min: number.min,
                max: number.max,
                is_x_value: number.is_x_value,
                source_id: resolve_source_id(number.source),
                source_name: resolve_source_name(number.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::SelectOptions(options) => DecisionView::SelectOptions {
                choice_step: choice_step(&options.ui_hints),
                choice_kind: option_choice_kind(ctx),
                player: decision_player_for(options.player).0,
                description: Self::text_with_visible_hidden_cards(
                    game,
                    ctx,
                    &options.description,
                    &decision_object_visible,
                ),
                min: options.min,
                max: options.max,
                options: {
                    let is_optional_cost_choice = options
                        .description
                        .to_ascii_lowercase()
                        .contains("optional cost");
                    options
                        .options
                        .iter()
                        .map(|opt| {
                            let (repeatable, max_count) = if is_optional_cost_choice {
                                optional_cost_selection_metadata(game, options.source, opt.index)
                            } else {
                                (opt.repeatable, opt.max_count)
                            };
                            let visible_object_id = opt
                                .object_id
                                .and_then(|id| decision_object_visible(id).then_some(id));
                            let visible_related_object_ids =
                                opt.related_object_ids.as_ref().map(|object_ids| {
                                    object_ids
                                        .iter()
                                        .filter(|id| decision_object_visible(**id))
                                        .map(|id| id.0)
                                        .collect::<Vec<_>>()
                                });
                            let description =
                                if opt.object_id.is_some() && visible_object_id.is_none() {
                                    hidden_object_label()
                                } else {
                                    opt.description.clone()
                                };
                            OptionView {
                                automation_identity: None,
                                index: opt.index,
                                description: Self::text_with_visible_hidden_cards(
                                    game,
                                    ctx,
                                    &description,
                                    &decision_object_visible,
                                ),
                                legal: opt.legal,
                                repeatable,
                                point_cost: opt.point_cost,
                                max_count,
                                object_id: visible_object_id.map(|id| id.0),
                                object_controller: visible_object_id
                                    .and_then(|id| {
                                        game.current_controller(id)
                                            .or_else(|| game.object(id).map(|obj| obj.owner))
                                    })
                                    .map(|controller| controller.0),
                                related_object_ids: visible_related_object_ids,
                            }
                        })
                        .collect()
                },
                source_id: resolve_source_id(options.source),
                source_name: resolve_source_name(options.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::Modes(modes) => DecisionView::SelectOptions {
                choice_step: None,
                choice_kind: option_choice_kind(ctx),
                player: decision_player_for(modes.player).0,
                description: format!("Choose mode for {}", modes.spell_name),
                min: modes.spec.min_modes,
                max: modes.spec.max_modes,
                options: modes
                    .spec
                    .modes
                    .iter()
                    .map(|mode| OptionView {
                        automation_identity: None,
                        index: mode.index,
                        description: mode.description.clone(),
                        legal: mode.legal,
                        repeatable: modes.spec.allow_repeated_modes,
                        point_cost: mode.point_cost,
                        max_count: Some(modes.spec.max_modes.min(u32::MAX as usize) as u32),
                        object_id: None,
                        object_controller: None,
                        related_object_ids: mode
                            .related_object_ids
                            .as_ref()
                            .map(|object_ids| object_ids.iter().map(|id| id.0).collect()),
                    })
                    .collect(),
                source_id: resolve_source_id(modes.source),
                source_name: resolve_source_name(modes.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::HybridChoice(hybrid) => DecisionView::SelectOptions {
                choice_step: None,
                choice_kind: option_choice_kind(ctx),
                player: decision_player_for(hybrid.player).0,
                description: format!(
                    "Choose how to pay pip {} of {}",
                    hybrid.pip_number, hybrid.spell_name
                ),
                min: 1,
                max: 1,
                options: hybrid
                    .options
                    .iter()
                    .map(|opt| OptionView {
                        automation_identity: None,
                        index: opt.index,
                        description: opt.label.clone(),
                        legal: true,
                        repeatable: false,
                        point_cost: 1,
                        max_count: Some(1),
                        object_id: None,
                        object_controller: None,
                        related_object_ids: None,
                    })
                    .collect(),
                source_id: resolve_source_id(hybrid.source),
                source_name: resolve_source_name(hybrid.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::Order(order) => DecisionView::SelectOptions {
                choice_step: None,
                choice_kind: option_choice_kind(ctx),
                player: decision_player_for(order.player).0,
                description: order.description.clone(),
                min: order.items.len(),
                max: order.items.len(),
                options: order
                    .items
                    .iter()
                    .enumerate()
                    .map(|(index, (object_id, name))| {
                        let is_real_object = game.object(*object_id).is_some();
                        let allowed = !order.private || decision_player_for(order.player) == perspective;
                        let visible = allowed && is_real_object && decision_object_visible(*object_id);
                        // A synthetic item (a pending trigger) points at the
                        // object it came from, so the client can preview it.
                        let related_object_ids = order
                            .item_source(index)
                            .filter(|source| game.object(*source).is_some())
                            .filter(|source| allowed && decision_object_visible(*source))
                            .map(|source| vec![source.0]);
                        OptionView {
                            automation_identity: order.automation_identities.get(index).cloned().flatten(),
                            index,
                            description: if allowed && (visible || !is_real_object) {
                                name.clone()
                            } else {
                                hidden_object_label()
                            },
                            legal: true,
                            repeatable: false,
                            point_cost: 1,
                            max_count: Some(1),
                            object_id: visible.then_some(object_id.0),
                            object_controller: visible
                                .then(|| {
                                    game.current_controller(*object_id)
                                        .or_else(|| game.object(*object_id).map(|obj| obj.owner))
                                        .map(|controller| controller.0)
                                })
                                .flatten(),
                            related_object_ids,
                        }
                    })
                    .collect(),
                source_id: resolve_source_id(order.source),
                source_name: resolve_source_name(order.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::Distribute(distribute) => DecisionView::SelectOptions {
                choice_step: None,
                choice_kind: option_choice_kind(ctx),
                player: decision_player_for(distribute.player).0,
                description: format!(
                    "{} (assign exactly {} total)",
                    distribute.description, distribute.total
                ),
                min: 0,
                max: distribute.total as usize,
                options: distribute
                    .targets
                    .iter()
                    .enumerate()
                    .map(|(index, target)| {
                        let visible_object_id = match &target.target {
                            Target::Object(object_id) => {
                                decision_object_visible(*object_id).then_some(*object_id)
                            }
                            _ => None,
                        };
                        OptionView {
                            automation_identity: None,
                            index,
                            description: if matches!(target.target, Target::Object(_))
                                && visible_object_id.is_none()
                            {
                                hidden_object_label()
                            } else {
                                target.name.clone()
                            },
                            legal: true,
                            repeatable: true,
                            point_cost: 1,
                            max_count: Some(distribute.total),
                            object_id: visible_object_id.map(|object_id| object_id.0),
                            object_controller: visible_object_id
                                .and_then(|object_id| {
                                    game.current_controller(object_id)
                                        .or_else(|| game.object(object_id).map(|obj| obj.owner))
                                })
                                .map(|controller| controller.0),
                            related_object_ids: None,
                        }
                    })
                    .collect(),
                source_id: resolve_source_id(distribute.source),
                source_name: resolve_source_name(distribute.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::Colors(colors) => {
                let choices = colors_for_context(colors);
                let repeatable_colors = !colors.same_color && colors.count > 1;
                DecisionView::SelectOptions {
                    choice_step: None,
                    choice_kind: option_choice_kind(ctx),
                    player: decision_player_for(colors.player).0,
                    description: colors.description.clone(),
                    min: if colors.count == 0 { 0 } else { 1 },
                    max: if colors.same_color {
                        1
                    } else {
                        (colors.count as usize).max(1)
                    },
                    options: choices
                        .into_iter()
                        .enumerate()
                        .map(|(index, color)| OptionView {
                            automation_identity: None,
                            index,
                            description: color_name(color).to_string(),
                            legal: true,
                            repeatable: repeatable_colors,
                            point_cost: 1,
                            max_count: Some(if repeatable_colors { colors.count } else { 1 }),
                            object_id: None,
                            object_controller: None,
                            related_object_ids: None,
                        })
                        .collect(),
                    source_id: resolve_source_id(colors.source),
                    source_name: resolve_source_name(colors.source),
                    context_text: context_text(),
                    consequence_text: consequence_text(),
                    reason: reason.clone(),
                }
            }
            DecisionContext::Counters(counters) => DecisionView::SelectCounters {
                player: decision_player_for(counters.player).0,
                description: format!(
                    "Choose up to {} counters to remove from {}",
                    counters.max_total, counters.target_name
                ),
                min_total: counters.min_total.to_string(),
                max_total: counters.max_total.to_string(),
                options: counters
                    .available_counters
                    .iter()
                    .enumerate()
                    .map(|(index, (counter_type, available))| OptionView {
                        automation_identity: None,
                        index,
                        description: format!(
                            "{} ({available} available)",
                            counter_type.description()
                        ),
                        legal: *available > 0,
                        repeatable: *available > 1,
                        point_cost: 1,
                        max_count: Some(*available),
                        object_id: None,
                        object_controller: None,
                        related_object_ids: None,
                    })
                    .collect(),
                source_id: resolve_source_id(counters.source),
                source_name: resolve_source_name(counters.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::Partition(partition) => DecisionView::SelectObjects {
                choice_step: None,
                player: decision_player_for(partition.player).0,
                description: format!(
                    "{} \u{2014} select cards to put on {}",
                    partition.description, partition.secondary_label
                ),
                min: 0,
                max: Some(partition.cards.len()),
                allow_partial_completion: false,
                automatic_public_reveal: false,
                private_gate: None,
                private_gate_qualifying: None,
                selection_alternatives: Vec::new(),
                selection_identity: selection_identity_name(SelectionIdentity::ObjectId),
                reveal_policy: selection_reveal_policy_name(SelectionRevealPolicy::None),
                candidates: partition
                    .cards
                    .iter()
                    .map(|(id, name)| ObjectChoiceView {
                        id: id.0,
                        name: name.clone(),
                        legal: true,
                        object_controller: game
                            .current_controller(*id)
                            .or_else(|| game.object(*id).map(|obj| obj.owner))
                            .map(|controller| controller.0),
                        selection_identity: selection_identity_name(SelectionIdentity::ObjectId),
                        reveal_policy: selection_reveal_policy_name(SelectionRevealPolicy::None),
                        stable_id: None,
                        hidden_ref: None,
                    })
                    .collect(),
                source_id: resolve_source_id(partition.source),
                source_name: resolve_source_name(partition.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::Proliferate(proliferate) => DecisionView::SelectOptions {
                choice_step: None,
                choice_kind: option_choice_kind(ctx),
                player: decision_player_for(proliferate.player).0,
                description: "Choose permanents and/or players to proliferate".to_string(),
                min: 0,
                max: proliferate.eligible_permanents.len() + proliferate.eligible_players.len(),
                options: proliferate
                    .eligible_permanents
                    .iter()
                    .enumerate()
                    .map(|(index, (_, name))| OptionView {
                        automation_identity: None,
                        index,
                        description: format!("Permanent: {name}"),
                        legal: true,
                        repeatable: false,
                        point_cost: 1,
                        max_count: Some(1),
                        object_id: proliferate
                            .eligible_permanents
                            .get(index)
                            .map(|(id, _)| id.0),
                        object_controller: proliferate
                            .eligible_permanents
                            .get(index)
                            .and_then(|(id, _)| {
                                game.current_controller(*id)
                                    .or_else(|| game.object(*id).map(|obj| obj.owner))
                            })
                            .map(|controller| controller.0),
                        related_object_ids: None,
                    })
                    .chain(proliferate.eligible_players.iter().enumerate().map(
                        |(offset, (_, name))| OptionView {
                            automation_identity: None,
                            index: proliferate.eligible_permanents.len() + offset,
                            description: format!("Player: {name}"),
                            legal: true,
                            repeatable: false,
                            point_cost: 1,
                            max_count: Some(1),
                            object_id: None,
                            object_controller: None,
                            related_object_ids: None,
                        },
                    ))
                    .collect(),
                source_id: resolve_source_id(proliferate.source),
                source_name: resolve_source_name(proliferate.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::SelectObjects(objects) => DecisionView::SelectObjects {
                choice_step: choice_step(&objects.ui_hints),
                player: decision_player_for(objects.player).0,
                description: objects.description.clone(),
                min: objects.min,
                max: objects.max,
                allow_partial_completion: objects.allow_partial_completion,
                automatic_public_reveal: objects.automatic_public_reveal,
                private_gate: objects.private_gate.map(|gate| gate.name()),
                private_gate_qualifying: objects.private_gate
                    .filter(|_| decision_player_for(objects.player) == perspective)
                    .map(|gate| private_gate_qualifying(game, gate, objects)),
                selection_alternatives: objects.alternatives.iter()
                    // Membership can reveal a hidden card's type. Only the chooser
                    // or a viewer who can see the whole pool may receive it.
                    .filter(|_| decision_player_for(objects.player) == perspective
                        || objects.candidates.iter().all(|c| decision_object_visible(c.id)))
                    .map(|rule| ObjectSelectionAlternativeView {
                    description: rule.description.clone(), min: rule.min, max: rule.max,
                    candidate_indices: objects.candidates.iter().enumerate()
                        .filter_map(|(i, c)| (c.legal && rule.candidates.contains(&c.id)).then_some(i)).collect(),
                }).collect(),
                selection_identity: selection_identity_name(objects.selection_identity),
                reveal_policy: selection_reveal_policy_name(objects.reveal_policy),
                candidates: objects
                    .candidates
                    .iter()
                    .enumerate()
                    .map(|(index, obj)| {
                        let visible = decision_object_visible(obj.id);
                        object_choice_view(
                            game,
                            obj.id,
                            &obj.name,
                            obj.legal,
                            visible,
                            obj.selection_identity.unwrap_or(objects.selection_identity),
                            obj.reveal_policy.unwrap_or(objects.reveal_policy),
                            redacted_choice_id(index),
                        )
                    })
                    .collect(),
                source_id: resolve_source_id(objects.source),
                source_name: resolve_source_name(objects.source),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason: reason.clone(),
            },
            DecisionContext::Targets(targets) => DecisionView::Targets {
                player: decision_player_for(targets.player).0,
                context: targets.context.clone(),
                requirements: targets
                    .requirements
                    .iter()
                    .map(|req| TargetRequirementView {
                        description: req.description.clone(),
                        min_targets: req.min_targets,
                        max_targets: req.max_targets,
                        additional_target_budget: req.additional_target_budget,
                        distinct_player_group: req.distinct_player_group,
                        legal_target_sets: req.legal_target_sets.iter().map(|set| {
                            set.iter().filter_map(|target| {
                                req.legal_targets.iter().position(|item| item == target)
                            }).collect()
                        }).collect(),
                        pair_constraint: req.shared_player_group.as_ref()
                            .and_then(|group| group.pair_constraint.as_ref())
                            .and_then(|pair| {
                                let prior = targets.requirements.get(pair.prior_requirement)?;
                                Some(TargetPairView {
                                    prior_requirement: pair.prior_requirement,
                                    allowed_pairs: pair.allowed_pairs.iter().filter_map(|(a, b)| {
                                        Some((
                                            prior.legal_targets.iter().position(|item| item == a)?,
                                            req.legal_targets.iter().position(|item| item == b)?,
                                        ))
                                    }).collect(),
                                })
                            }),
                        legal_targets: req
                            .legal_targets
                            .iter()
                            .enumerate()
                            .map(|(index, target)| {
                                target_choice_view(
                                    game,
                                    perspective,
                                    viewed_cards,
                                    Some(ctx),
                                    index,
                                    target,
                                )
                            })
                            .collect(),
                    })
                    .collect(),
                source_id: ui_source_object_id(Some(targets.source)),
                source_name: resolve_source_name(Some(targets.source)),
                context_text: context_text(),
                consequence_text: consequence_text(),
                reason,
            },
            DecisionContext::Attackers(attackers) => DecisionView::Attackers {
                player: wasm_game_impl::decision_player_for_context(game, ctx).0,
                attacker_options: attackers
                    .attacker_options
                    .iter()
                    .map(|option| AttackerOptionView {
                        creature: option.creature.0,
                        creature_name: option.creature_name.clone(),
                        valid_targets: option
                            .valid_targets
                            .iter()
                            .map(|target| attack_target_view(game, target))
                            .collect(),
                        must_attack: option.must_attack,
                    })
                    .collect(),
            },
            DecisionContext::Blockers(blockers) => DecisionView::Blockers {
                player: wasm_game_impl::decision_player_for_context(game, ctx).0,
                blocker_options: blockers
                    .blocker_options
                    .iter()
                    .map(|option| BlockerOptionView {
                        attacker: option.attacker.0,
                        attacker_name: option.attacker_name.clone(),
                        valid_blockers: option
                            .valid_blockers
                            .iter()
                            .map(|(id, name)| BlockerChoiceView {
                                id: id.0,
                                name: name.clone(),
                            })
                            .collect(),
                        min_blockers: option.min_blockers,
                    })
                    .collect(),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum GameOverView {
    Winner { player: u8, name: String },
    Draw,
    Remaining { players: Vec<u8> },
}

impl GameOverView {
    fn from_result(game: &GameState, result: &GameResult) -> Self {
        match result {
            GameResult::Winner(player) => GameOverView::Winner {
                player: player.0,
                name: game
                    .player(*player)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| format!("Player {}", player.0 + 1)),
            },
            GameResult::Draw => GameOverView::Draw,
            GameResult::Remaining(players) => GameOverView::Remaining {
                players: players.iter().map(|p| p.0).collect(),
            },
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
struct CounterAllocation {
    index: usize,
    count: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum UiCommand {
    SetPriorityPolicy { player: u8, policy: wasm_game_impl::SharedPriorityPolicy },
    CancelPriorityYield { player: u8 },
    /// CR 732.2a: the priority holder proposes repeating recorded steps.
    ProposeLoopShortcut {
        steps: serde_json::Value,
        iterations: u32,
    },
    /// CR 732.2b: the next player accepts (same count) or shortens.
    RespondLoopShortcut {
        player: u8,
        iterations: u32,
        #[serde(default)]
        interrupt_at: Option<u32>,
    },
    /// The proposer hands the requested iteration back to manual priority.
    StepLoopShortcut { player: u8 },
    /// The proposer ends the shortcut.
    CancelLoopShortcut { player: u8 },
    PriorityYield {
        mode: wasm_game_impl::PassMode,
        stops: Vec<String>,
    },
    PriorityAction {
        #[serde(default)]
        action_index: Option<usize>,
        #[serde(default)]
        action_ref: Option<PriorityActionRef>,
    },
    NumberChoice {
        value: u32,
    },
    TextChoice {
        value: String,
    },
    SelectOptions {
        option_indices: Vec<usize>,
    },
    SelectCounters {
        allocations: Vec<CounterAllocation>,
    },
    SelectObjects {
        object_ids: Vec<u64>,
        #[serde(default)]
        object_stable_ids: Vec<Option<u64>>,
        #[serde(default)]
        object_hidden_refs: Vec<Option<HiddenObjectRef>>,
    },
    SelectTargets {
        targets: Vec<TargetInput>,
    },
    DeclareAttackers {
        declarations: Vec<AttackerDeclarationInput>,
        #[serde(default)]
        bands: Vec<Vec<u64>>,
    },
    DeclareBlockers {
        declarations: Vec<BlockerDeclarationInput>,
    },
    ManaPayment {
        response: ManaPaymentCommand,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum ManaPaymentCommand {
    Confirm {
        plan_id: String,
        request_hash: String,
    },
    Replan {
        #[serde(default)]
        required_source_ids: Vec<String>,
        #[serde(default)]
        required_activations: Vec<ManaPaymentActivationCommand>,
        #[serde(default)]
        required_alternatives: Vec<ManaPaymentAlternativeCommand>,
        #[serde(default)]
        excluded_source_ids: Vec<String>,
        #[serde(default)]
        preserved_source_ids: Vec<String>,
        #[serde(default)]
        prefer_life: bool,
        #[serde(default)]
        required_life_pips: Vec<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x_allocation: Option<[u32; 5]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actual_mana_allocation: Option<[u32; 6]>,
    },
    Activate {
        source_id: String,
        ability_index: usize,
    },
    Cancel,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct ManaPaymentActivationCommand {
    source_id: String,
    ability_index: usize,
    #[serde(default)]
    color_restriction: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct ManaPaymentAlternativeCommand {
    source_id: String,
    payment_kind: String,
}

impl ManaPaymentCommand {
    fn into_runtime(self) -> Result<ironsmith::mana_payment::ManaPaymentResponse, JsValue> {
        match self {
            Self::Confirm {
                plan_id,
                request_hash,
            } => Ok(ironsmith::mana_payment::ManaPaymentResponse::Confirm {
                plan_id: plan_id
                    .parse()
                    .map_err(|_| JsValue::from_str("invalid mana payment plan id"))?,
                request_hash: request_hash
                    .parse()
                    .map_err(|_| JsValue::from_str("invalid mana payment request hash"))?,
            }),
            Self::Replan {
                required_source_ids,
                required_activations,
                required_alternatives,
                excluded_source_ids,
                preserved_source_ids,
                prefer_life,
                required_life_pips,
                x_allocation,
                actual_mana_allocation,
            } => Ok(ironsmith::mana_payment::ManaPaymentResponse::Replan {
                preferences: ironsmith::mana_payment::ManaPaymentPreferences {
                    required_sources: parse_mana_payment_source_ids(
                        required_source_ids,
                        "required",
                    )?,
                    required_activations: required_activations
                        .into_iter()
                        .map(ManaPaymentActivationCommand::into_runtime)
                        .collect::<Result<Vec<_>, _>>()?,
                    required_alternatives: required_alternatives
                        .into_iter()
                        .map(ManaPaymentAlternativeCommand::into_runtime)
                        .collect::<Result<Vec<_>, _>>()?,
                    excluded_sources: parse_mana_payment_source_ids(
                        excluded_source_ids,
                        "excluded",
                    )?,
                    preserve_sources: parse_mana_payment_source_ids(
                        preserved_source_ids,
                        "preserved",
                    )?,
                    prefer_life,
                    x_allocation: x_allocation.map(ironsmith_core::mana::XManaAllocation),
                    actual_mana_allocation: actual_mana_allocation.map(ironsmith_core::mana::ActualManaAllocation),
                    required_life_pips: required_life_pips
                        .into_iter()
                        .map(ironsmith::mana_payment::ManaPipId)
                        .collect(),
                },
            }),
            Self::Activate {
                source_id,
                ability_index,
            } => Ok(ironsmith::mana_payment::ManaPaymentResponse::Activate {
                source: parse_mana_payment_source_id(&source_id, "activation")?,
                ability_index,
            }),
            Self::Cancel => Ok(ironsmith::mana_payment::ManaPaymentResponse::Cancel),
        }
    }
}

impl ManaPaymentActivationCommand {
    fn into_runtime(self) -> Result<ironsmith::mana_payment::RequiredManaActivation, JsValue> {
        let source = parse_mana_payment_source_id(&self.source_id, "activation")?;
        let color_restriction = self
            .color_restriction
            .filter(|colors| !colors.is_empty())
            .map(|colors| {
                if matches!(colors.as_slice(), [name] if name.eq_ignore_ascii_case("colorless")) {
                    return Ok(Vec::new());
                }
                colors
                    .into_iter()
                    .map(|color| {
                        ironsmith::color::Color::from_name(&color).ok_or_else(|| {
                            JsValue::from_str(&format!(
                                "invalid mana payment color restriction: {color}"
                            ))
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?;
        Ok(ironsmith::mana_payment::RequiredManaActivation {
            source,
            ability_index: self.ability_index,
            color_restriction,
        })
    }
}

impl ManaPaymentAlternativeCommand {
    fn into_runtime(self) -> Result<ironsmith::mana_payment::RequiredAlternativePayment, JsValue> {
        let source = parse_mana_payment_source_id(&self.source_id, "alternative")?;
        let kind = match self.payment_kind.as_str() {
            "convoke" => ironsmith::mana_payment::ManaPaymentSourceKind::Convoke,
            "improvise" => ironsmith::mana_payment::ManaPaymentSourceKind::Improvise,
            "delve" => ironsmith::mana_payment::ManaPaymentSourceKind::Delve,
            "waterbend" => ironsmith::mana_payment::ManaPaymentSourceKind::Waterbend,
            "put_minus_one_counter" => ironsmith::mana_payment::ManaPaymentSourceKind::PutMinusOneCounter,
            other => {
                return Err(JsValue::from_str(&format!(
                    "invalid mana payment alternative kind: {other}"
                )));
            }
        };
        Ok(ironsmith::mana_payment::RequiredAlternativePayment { source, kind })
    }
}

fn parse_mana_payment_source_id(id: &str, preference: &str) -> Result<ObjectId, JsValue> {
    id.parse::<u64>().map(ObjectId::from_raw).map_err(|_| {
        JsValue::from_str(&format!(
            "invalid {preference} mana payment source id: {id}"
        ))
    })
}

fn parse_mana_payment_source_ids(
    ids: Vec<String>,
    preference: &str,
) -> Result<Vec<ObjectId>, JsValue> {
    ids.into_iter()
        .map(|id| parse_mana_payment_source_id(&id, preference))
        .collect()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum TargetInput {
    Player { player: u8 },
    Object { object: u64 },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum AttackTargetInput {
    Player { player: u8 },
    Planeswalker { object: u64 },
    Battle { object: u64 },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct AttackerDeclarationInput {
    creature: u64,
    target: AttackTargetInput,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct BlockerDeclarationInput {
    blocker: u64,
    blocking: u64,
}

#[derive(Debug, Clone)]
enum ReplayDecisionAnswer {
    Boolean(bool),
    Number(u32),
    Text(String),
    Options(Vec<usize>),
    ManaPayment(ironsmith::mana_payment::ManaPaymentResponse),
    Objects(Vec<ObjectId>),
    Order(Vec<ObjectId>),
    Distribute(Vec<(Target, u32)>),
    Colors(Vec<ironsmith::color::Color>),
    Counters(Vec<(ironsmith::object::CounterType, u32)>),
    Partition(Vec<ObjectId>),
    Proliferate(ironsmith::decisions::specs::ProliferateResponse),
    Targets(Vec<Target>),
    Priority(LegalAction),
    Attackers(Vec<ironsmith::decisions::spec::AttackerDeclaration>),
    Blockers(Vec<ironsmith::decisions::spec::BlockerDeclaration>),
}

#[derive(Debug, Clone)]
struct ReplayCheckpoint {
    game: Box<GameState>,
    trigger_queue: TriggerQueue,
    priority_state: PriorityLoopState,
    game_over: Option<GameResult>,
    id_counters: ironsmith::ids::IdCountersSnapshot,
    /// Public hand identities already disclosed at this Undo boundary. This is
    /// knowledge, including audit views, rather than a reversible zone count.
    public_hand_disclosures: HashSet<(PlayerId, ObjectId)>,
    payment_disclosure_generation: u64,
    /// How many irreversible mana activations had been latched when this
    /// checkpoint was taken. Restoring it undoes only what came after.
    irreversible_mana_lock_generation: u64,
    /// Diagnostic tag identifying where this checkpoint was captured.
    diag_tag: &'static str,
}

/// Distinguishes user-action replays from auto-advance replays.
#[derive(Debug, Clone)]
enum ReplayRoot {
    /// User chose a priority response (cast spell, activate ability, etc.)
    Response(PriorityResponse),
    /// The game loop is auto-advancing and hit a decision (e.g. triggered ability targeting).
    Advance,
    /// A forced reveal needs replay to answer an immediate face-up program.
    ForceTurnFaceUp { player: PlayerId, object: ObjectId },
    /// A card was injected directly into a zone and needs replay to resolve nested prompts.
    AddCardToZone {
        player: PlayerId,
        card_name: String,
        zone: Zone,
        skip_triggers: bool,
    },
    /// Isolated cost answers; only authenticated final source replay commits.
    PrivateHandSpecialAction(ironsmith::special_actions::private_cost_admission::PrivateCostReservation),
}

#[derive(Debug, Clone)]
struct PendingReplayAction {
    checkpoint: ReplayCheckpoint,
    root: ReplayRoot,
    nested_answers: Vec<ReplayDecisionAnswer>,
}

#[derive(Debug, Clone)]
struct LivePriorityContinuation {
    checkpoint: ReplayCheckpoint,
    root: PendingPriorityContinuation,
    // Polls and APNAP choices skip departing seats on replay. Never feed a
    // departed player's answer to the next player in turn order.
    answers: Vec<(PlayerId, ReplayDecisionAnswer)>,
    speculative_progress: Option<GameProgress>,
}

#[derive(Debug, Clone)]
enum ReplayOutcome {
    NeedsDecision(DecisionContext),
    Complete(GameProgress),
}

fn ui_command_kind(command: &UiCommand) -> &'static str {
    match command {
        UiCommand::SetPriorityPolicy { .. } => "set_priority_policy",
        UiCommand::CancelPriorityYield { .. } => "cancel_priority_yield",
        UiCommand::ProposeLoopShortcut { .. } => "propose_loop_shortcut",
        UiCommand::RespondLoopShortcut { .. } => "respond_loop_shortcut",
        UiCommand::StepLoopShortcut { .. } => "step_loop_shortcut",
        UiCommand::CancelLoopShortcut { .. } => "cancel_loop_shortcut",
        UiCommand::PriorityYield { .. } => "priority_yield",
        UiCommand::PriorityAction { .. } => "priority_action",
        UiCommand::SelectTargets { .. } => "select_targets",
        UiCommand::SelectOptions { .. } => "select_options",
        UiCommand::SelectCounters { .. } => "select_counters",
        UiCommand::SelectObjects { .. } => "select_objects",
        UiCommand::NumberChoice { .. } => "number_choice",
        UiCommand::TextChoice { .. } => "text_choice",
        UiCommand::DeclareAttackers { .. } => "declare_attackers",
        UiCommand::DeclareBlockers { .. } => "declare_blockers",
        UiCommand::ManaPayment { .. } => "mana_payment",
    }
}

fn replay_root_kind(root: &ReplayRoot) -> &'static str {
    match root {
        ReplayRoot::Response(_) => "response",
        ReplayRoot::PrivateHandSpecialAction(_) => "private_hand_special_action",
        ReplayRoot::Advance => "advance",
        ReplayRoot::AddCardToZone { .. } => "add_card_to_zone",
        ReplayRoot::ForceTurnFaceUp { .. } => "force_turn_face_up",
    }
}

fn game_progress_kind(progress: &GameProgress) -> &'static str {
    match progress {
        GameProgress::NeedsDecisionCtx(_) => "needs_decision",
        GameProgress::Continue => "continue",
        GameProgress::GameOver(_) => "game_over",
        GameProgress::Suspended(_) => "suspended",
        GameProgress::StackResolved => "stack_resolved",
    }
}

fn replay_outcome_kind(outcome: &ReplayOutcome) -> &'static str {
    match outcome {
        ReplayOutcome::NeedsDecision(_) => "needs_decision",
        ReplayOutcome::Complete(_) => "complete",
    }
}

#[derive(Debug)]
struct WasmReplayDecisionMaker {
    answers: VecDeque<ReplayDecisionAnswer>,
    pending_context: Option<DecisionContext>,
    pending_game: Option<Box<GameState>>,
    viewed_cards: Option<ActiveViewedCards>,
    audit_viewed_cards: Vec<ActiveViewedCards>,
    /// The pending prompt was raised after the action itself was complete.
    prompt_follows_action: bool,
}

impl WasmReplayDecisionMaker {
    fn from_continuation(continuation: &LivePriorityContinuation) -> Self {
        let mut dm = Self::new(&[]);
        dm.answers.extend(continuation.answers.iter().map(|(_, answer)| answer.clone()));
        dm
    }

    fn new(answers: &[ReplayDecisionAnswer]) -> Self {
        Self {
            answers: answers.iter().cloned().collect(),
            pending_context: None,
            pending_game: None,
            viewed_cards: None,
            audit_viewed_cards: Vec::new(),
            prompt_follows_action: false,
        }
    }

    fn capture_once(&mut self, ctx: DecisionContext) {
        if self.pending_context.is_none() {
            self.prompt_follows_action = ironsmith::game_loop::settling_between_actions();
            self.pending_context = Some(ctx);
        }
    }

    fn capture_once_for_game(&mut self, game: &GameState, ctx: DecisionContext) {
        if self.pending_context.is_none() {
            self.pending_game = Some(Box::new(game.clone()));
        }
        let enriched = ironsmith::decisions::context::enrich_display_hints(game, ctx);
        merge_hidden_decision_views(
            game,
            &mut self.viewed_cards,
            &mut self.audit_viewed_cards,
            &enriched,
        );
        self.capture_once(enriched);
    }

    fn acknowledge_card_prompt(&mut self, game: &GameState, ctx: DecisionContext) {
        if self.pending_context.is_some() {
            return;
        }
        let mut cards: Vec<ObjectId> = match &ctx {
            DecisionContext::SelectObjects(ctx) => {
                ctx.candidates.iter().map(|item| item.id).collect()
            }
            DecisionContext::SelectOptions(ctx) => ctx
                .options
                .iter()
                .filter_map(|item| item.object_id)
                .collect(),
            DecisionContext::Order(ctx) => ctx.items.iter().map(|(id, _)| *id).collect(),
            DecisionContext::Partition(ctx) => ctx.cards.iter().map(|(id, _)| *id).collect(),
            DecisionContext::Targets(ctx) => ctx
                .requirements
                .iter()
                .flat_map(|requirement| {
                    requirement
                        .legal_targets
                        .iter()
                        .filter_map(|target| match target {
                            Target::Object(id) => Some(*id),
                            _ => None,
                        })
                })
                .collect(),
            _ => return,
        };
        // Filtered searches show nonmatching cards too. A submitted prompt
        // acknowledges all identities it displayed, not only legal choices.
        cards.extend(
            ctx.hidden_card_views()
                .iter()
                .flat_map(|view| view.object_ids.iter().copied()),
        );
        // Candidate-only hidden views are synthesized while awaiting an
        // answer. Reconstruct them on replay before acknowledging that answer.
        if self.viewed_cards.is_none() {
            let enriched = ironsmith::decisions::context::enrich_display_hints(game, ctx.clone());
            merge_hidden_decision_views(
                game,
                &mut self.viewed_cards,
                &mut self.audit_viewed_cards,
                &enriched,
            );
        }
        let Some(view) = self.viewed_cards.as_mut() else {
            return;
        };
        let player = ctx.player();
        if ctx.source().is_none()
            || ctx.source() != view.source
            || (!view.public
                && game.controlling_player_for(player) != game.controlling_player_for(view.viewer))
            || view.cards.is_empty()
            || !view.cards.iter().enumerate().all(|(index, id)| {
                let stable_id = view.stable_id_at(index, *id);
                cards
                    .iter()
                    .any(|candidate| stable_id_for_viewed_card(game, *candidate) == stable_id)
            })
        {
            return;
        }
        if !view.acknowledged_by.contains(&player) {
            view.acknowledged_by.push(player);
        }
    }

    fn finish(
        self,
    ) -> (
        Option<DecisionContext>,
        Option<ActiveViewedCards>,
        Vec<ActiveViewedCards>,
        Option<Box<GameState>>,
    ) {
        (
            self.pending_context,
            self.viewed_cards,
            self.audit_viewed_cards,
            self.pending_game,
        )
    }
}

impl DecisionMaker for WasmReplayDecisionMaker {
    fn awaiting_choice(&self) -> bool {
        self.pending_context.is_some()
    }

    fn decide_boolean(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Boolean(value)) => {
                let value = *value;
                self.answers.pop_front();
                value
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::Boolean(ctx.clone()));
                false
            }
        }
    }

    fn decide_number(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Number(value)) => {
                let value = *value;
                self.answers.pop_front();
                value
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::Number(ctx.clone()));
                ctx.min
            }
        }
    }

    fn decide_text(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Text(value)) => {
                let value = value.clone();
                self.answers.pop_front();
                value
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::TextInput(ctx.clone()));
                ctx.initial_value.clone().unwrap_or_default()
            }
        }
    }

    fn decide_objects(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Objects(ids)) => {
                let ids = ids.clone();
                self.answers.pop_front();
                self.acknowledge_card_prompt(game, DecisionContext::SelectObjects(ctx.clone()));
                ids
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::SelectObjects(ctx.clone()));
                if ctx.allow_partial_completion {
                    Vec::new()
                } else {
                    ctx.candidates
                        .iter()
                        .filter(|candidate| candidate.legal)
                        .map(|candidate| candidate.id)
                        .take(ctx.min)
                        .collect()
                }
            }
        }
    }

    fn decide_options(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Options(indices)) => {
                let indices = indices.clone();
                self.answers.pop_front();
                self.acknowledge_card_prompt(game, DecisionContext::SelectOptions(ctx.clone()));
                indices
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::SelectOptions(ctx.clone()));
                let mut selected = Vec::new();
                let mut counts: std::collections::HashMap<usize, usize> =
                    std::collections::HashMap::new();
                let legal: Vec<_> = ctx.options.iter().filter(|option| option.legal).collect();
                while selected.len() < ctx.min {
                    let mut added = false;
                    for option in &legal {
                        let current = counts.get(&option.index).copied().unwrap_or(0);
                        let limit = if option.repeatable {
                            option
                                .max_count
                                .map(|count| count as usize)
                                .unwrap_or(usize::MAX)
                        } else {
                            1
                        };
                        if current >= limit {
                            continue;
                        }
                        selected.push(option.index);
                        counts.insert(option.index, current + 1);
                        added = true;
                        break;
                    }
                    if !added {
                        break;
                    }
                }
                selected
            }
        }
    }

    fn decide_mana_payment(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::ManaPaymentContext,
    ) -> ironsmith::mana_payment::ManaPaymentResponse {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::ManaPayment(response)) => {
                let response = response.clone();
                self.answers.pop_front();
                response
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::ManaPayment(ctx.clone()));
                ironsmith::mana_payment::ManaPaymentResponse::Cancel
            }
        }
    }

    fn decide_priority(
        &mut self,
        _game: &GameState,
        ctx: &ironsmith::decisions::context::PriorityContext,
    ) -> LegalAction {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Priority(action)) => {
                let action = action.clone();
                self.answers.pop_front();
                action
            }
            _ => ctx
                .actions
                .iter()
                .find(|action| matches!(action, LegalAction::PassPriority))
                .cloned()
                .unwrap_or_else(|| {
                    ctx.actions
                        .first()
                        .cloned()
                        .unwrap_or(LegalAction::PassPriority)
                }),
        }
    }

    fn decide_targets(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Targets(targets)) => {
                let targets = targets.clone();
                self.answers.pop_front();
                self.acknowledge_card_prompt(game, DecisionContext::Targets(ctx.clone()));
                targets
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::Targets(ctx.clone()));
                normalize_targets_for_requirements(&ctx.requirements, Vec::new())
                    .unwrap_or_default()
            }
        }
    }

    fn decide_attackers(
        &mut self,
        _game: &GameState,
        ctx: &ironsmith::decisions::context::AttackersContext,
    ) -> Vec<ironsmith::decisions::spec::AttackerDeclaration> {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Attackers(declarations)) => {
                let declarations = declarations.clone();
                self.answers.pop_front();
                declarations
            }
            _ => ctx
                .attacker_options
                .iter()
                .filter(|option| option.must_attack)
                .filter_map(|option| {
                    option.valid_targets.first().map(|target| {
                        ironsmith::decisions::spec::AttackerDeclaration {
                            creature: option.creature,
                            target: target.clone(),
                        }
                    })
                })
                .collect(),
        }
    }

    fn decide_blockers(
        &mut self,
        _game: &GameState,
        _ctx: &ironsmith::decisions::context::BlockersContext,
    ) -> Vec<ironsmith::decisions::spec::BlockerDeclaration> {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Blockers(declarations)) => {
                let declarations = declarations.clone();
                self.answers.pop_front();
                declarations
            }
            _ => Vec::new(),
        }
    }

    fn decide_order(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Order(order)) => {
                let order = order.clone();
                self.answers.pop_front();
                self.acknowledge_card_prompt(game, DecisionContext::Order(ctx.clone()));
                order
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::Order(ctx.clone()));
                ctx.items.iter().map(|(id, _)| *id).collect()
            }
        }
    }

    fn decide_distribute(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Distribute(distribution)) => {
                let distribution = distribution.clone();
                self.answers.pop_front();
                distribution
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::Distribute(ctx.clone()));
                Vec::new()
            }
        }
    }

    fn decide_colors(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::ColorsContext,
    ) -> Vec<ironsmith::color::Color> {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Colors(colors)) => {
                let colors = colors.clone();
                self.answers.pop_front();
                colors
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::Colors(ctx.clone()));
                vec![ironsmith::color::Color::Green; ctx.count as usize]
            }
        }
    }

    fn decide_counters(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::CountersContext,
    ) -> Vec<(ironsmith::object::CounterType, u32)> {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Counters(counters)) => {
                let counters = counters.clone();
                self.answers.pop_front();
                counters
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::Counters(ctx.clone()));
                Vec::new()
            }
        }
    }

    fn decide_partition(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Partition(partition)) => {
                let partition = partition.clone();
                self.answers.pop_front();
                self.acknowledge_card_prompt(game, DecisionContext::Partition(ctx.clone()));
                partition
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::Partition(ctx.clone()));
                Vec::new()
            }
        }
    }

    fn decide_proliferate(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::ProliferateContext,
    ) -> ironsmith::decisions::specs::ProliferateResponse {
        match self.answers.front() {
            Some(ReplayDecisionAnswer::Proliferate(response)) => {
                let response = response.clone();
                self.answers.pop_front();
                response
            }
            _ => {
                self.capture_once_for_game(game, DecisionContext::Proliferate(ctx.clone()));
                ironsmith::decisions::specs::ProliferateResponse::default()
            }
        }
    }

    fn view_cards(
        &mut self,
        game: &GameState,
        viewer: PlayerId,
        cards: &[ObjectId],
        ctx: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        let mut record = |cards: &[ObjectId], ctx: &ironsmith::decisions::context::ViewCardsContext| {
            if !ctx.audit_only {
                merge_active_viewed_cards(game, &mut self.viewed_cards, viewer, cards, ctx);
            }
            merge_audit_viewed_cards(game, &mut self.audit_viewed_cards, viewer, cards, ctx);
        };
        // Turning a merged permanent face down turns down each of its cards.
        // Looking at the permanent must reach those physical faces (CR 731.2f).
        let merged = |id: ObjectId| game.object(id).filter(|_| game.is_face_down(id))
            .and_then(|object| game.merged_permanent(object.stable_id));
        if ctx.zone == Zone::Battlefield && cards.iter().any(|&id| merged(id).is_some()) {
            let mut groups = BTreeMap::<PlayerId, Vec<ObjectId>>::new();
            for &id in cards {
                if let Some(group) = merged(id) {
                    for component in &group.components {
                        groups.entry(component.object.owner).or_default().push(component.object.id);
                    }
                } else {
                    let owner = game.object(id).map_or(ctx.subject, |object| object.owner);
                    groups.entry(owner).or_default().push(id);
                }
            }
            for (owner, cards) in groups {
                let mut physical_view = ctx.clone();
                physical_view.subject = owner;
                record(&cards, &physical_view);
            }
        } else {
            record(cards, ctx);
        }
    }
}

/// Browser-exposed game handle.
#[derive(Debug, Clone)]
struct GrandMeleeHostLane {
    runner: Option<ironsmith::turn_runner::TurnRunner>,
    runner_awaiting_priority: bool,
    trigger_queue: TriggerQueue,
    priority_state: PriorityLoopState,
}

#[wasm_bindgen]
pub struct WasmGame {
    duel_ai: Option<(u8, Box<ironsmith_duel_ai::Opponent>)>,
    priority_grants: wasm_game_impl::SharedPriorityGrants,
    pass_intents: std::collections::BTreeMap<u8, wasm_game_impl::PassIntent>,
    /// Session catalog of registered sticker sheets, keyed by lowercase name.
    sticker_sheet_catalog: HashMap<String, wasm_game_impl::StickerSheetSpec>,
    /// Sheets each player brought to the match being set up (CR 123.2).
    pending_sticker_sheet_pools: Option<Vec<Vec<String>>>,
    /// Sheets each player chose; they stay revealed all game (CR 123.2c).
    revealed_sticker_sheets: Vec<(PlayerId, Vec<String>)>,
    /// The CR 732.2 loop shortcut being agreed or replayed.
    loop_shortcut: Option<wasm_game_impl::LoopShortcut>,
    /// A speculative branch may request private material without consuming it.
    previewing_crypto_requirements: bool,
    /// Live batches skip rendering only. They still require authenticated openings.
    deferring_priority_snapshot: bool,
    runtime_identity_origin_available: bool,
    runtime_savepoints: HashMap<u32, Box<wasm_game_impl::RuntimeSavepoint>>,
    next_runtime_savepoint: u32,
    priority_analysis_job: Option<Box<PriorityAnalysisJob>>,
    priority_affordability_cache: HashMap<PlayerId, Vec<LegalAction>>,
    priority_affordability_seed_key: Option<SnapshotCacheKey>,
    priority_affordability_completed_key: Option<SnapshotCacheKey>,
    payment_analysis_job: Option<Box<PaymentAnalysisJob>>,
    inspector_analysis_job: Option<Box<InspectorAnalysisJob>>,
    /// Node pops the last analysis slice consumed. A slice that spends fewer
    /// nodes than its budget was bound by the fixed cost of re-enumerating the
    /// menu, which is what the worker's slice scheduler needs in order to size
    /// the next slice instead of shrinking it toward uselessness.
    last_analysis_slice_nodes: usize,
    game: GameState,
    registry: CardRegistry,
    trigger_queue: TriggerQueue,
    priority_state: PriorityLoopState,
    pregame: Option<PregameState>,
    match_format: MatchFormatInput,
    pending_decision: Option<DecisionContext>,
    pending_replay_action: Option<PendingReplayAction>,
    /// Checkpoint at the start of the current user-initiated spell/ability
    /// action chain. Unlike `pending_replay_action`, this survives nested
    /// prompts while the action is still being announced or paid. Once the
    /// spell or ability is committed and resolution produces a follow-up
    /// prompt, this checkpoint is cleared so Undo does not rewind a resolving
    /// action.
    pending_action_checkpoint: Option<ReplayCheckpoint>,
    /// Root priority response for the current live action chain.
    pending_live_action_root: Option<PriorityResponse>,
    /// Whether this runtime holds announced actions back from the match.
    action_draft: wasm_game_impl::ActionDraftMode,
    prompt_follows_action: bool,
    payment_disclosure: Option<wasm_game_impl::PaymentDisclosureCommitment>,
    payment_disclosure_generation: u64,
    /// Replayable suspended live priority computation plus any nested answers
    /// already provided for it.
    pending_live_continuation: Option<LivePriorityContinuation>,
    game_over: Option<GameResult>,
    perspective: PlayerId,
    /// The unified turn state machine. Created lazily on first advance.
    runner: Option<ironsmith::turn_runner::TurnRunner>,
    /// Turn-runner, trigger, and priority cursors belonging to nonfocused
    /// Grand Melee marker lanes.
    grand_melee_host_lanes: HashMap<u32, GrandMeleeHostLane>,
    /// Host-side runner/priority state suspended at each runtime subgame boundary.
    suspended_subgame_hosts: Vec<(
        Option<ironsmith::turn_runner::TurnRunner>,
        bool,
        TriggerQueue,
        PriorityLoopState,
        HashMap<u32, GrandMeleeHostLane>,
    )>,
    /// True when the TurnRunner has yielded RunPriority and we're inside
    /// the priority loop waiting for it to complete.
    /// Legacy zone-edit callers can enter play by requesting the first decision.
    pending_puzzle_start: bool,
    runner_awaiting_priority: bool,
    /// True when the pending_decision came from TurnRunner (attacker/blocker/discard
    /// decisions) rather than from the priority loop.
    runner_pending_decision: bool,
    /// When true, cleanup discard decisions are auto-resolved with random cards.
    auto_cleanup_discard: bool,
    /// Snapshot of game state when the player first got priority in the current
    /// priority round.  `cancelDecision` rolls back to this point so that
    /// mana-ability activations, partial casts, etc. are all undone.
    priority_epoch_checkpoint: Option<ReplayCheckpoint>,
    /// True once an undoable user action has successfully committed in the
    /// current priority epoch.
    priority_epoch_has_undoable_action: bool,
    /// Latched for the current priority epoch when an irreversible mana ability
    /// activation has occurred (for example sacrifice/counter/life side effects).
    priority_epoch_undo_locked_by_mana: bool,
    /// Counts every latch of `priority_epoch_undo_locked_by_mana`, so a
    /// pending action can tell a lock from before it began (which cancelling
    /// it does not undo) from one caused by its own chain.
    irreversible_mana_lock_generation: u64,
    priority_epoch_undo_locked_by_disclosure: bool,
    /// Stable id of the most recent reversible land-for-mana tap committed in
    /// the current priority epoch.
    priority_epoch_undo_land_stable_id: Option<u64>,
    /// User-configured minimum semantic threshold for card addition (0.0 = no filter).
    semantic_threshold: f32,
    /// Monotonic UI snapshot sequence so the frontend can process one-shot batches once.
    snapshot_serial: u64,
    /// Most recent transient card-view event visible to the current perspective.
    active_viewed_cards: Option<ActiveViewedCards>,
    /// All hidden-card view events emitted by the most recent resolved command.
    active_audit_viewed_cards: Vec<ActiveViewedCards>,
    /// Display and audit view at a suspended instruction boundary. Physical
    /// state remains in the transaction checkpoint until resolution completes.
    pending_decision_game: Option<Box<GameState>>,
    /// Crypto material required by the most recent resolved command.
    last_crypto_requirements: Vec<CryptoRequirementView>,
    /// Hidden/random snapshot captured immediately before the command currently
    /// being resolved. Consumed by the next snapshot after dispatch.
    pending_crypto_audit_before: Option<CryptoAuditState>,
    /// UI-only top stack entry that is currently resolving while a prompt is open.
    active_resolving_stack_object: Option<StackObjectSnapshot>,
    /// Last decklists loaded into the current session, indexed by player.
    loaded_decks: Vec<Vec<String>>,
    /// Browser-loaded card source parse blocks, keyed by normalized lookup name.
    external_parse_sources: HashMap<String, (String, String)>,
    original_printed_card_sources: HashMap<ironsmith::ids::CardId, String>,
    pending_setup_shuffles: Vec<PlayerId>,
    /// Browser-loaded compile errors for card groups that were present but not usable.
    external_compile_errors: HashMap<String, String>,
    /// Browser-loaded semantic scores for card names and aliases.
    external_semantic_scores: HashMap<String, f32>,
    /// Timing breakdown for the most recent snapshot build/encode pass.
    last_snapshot_perf: Option<SnapshotPerfMetrics>,
    /// Timing breakdown for the most recent replay execution inside dispatch.
    last_replay_execution_perf: Option<ReplayExecutionPerfMetrics>,
    /// Timing breakdown for the most recent `advance_until_decision` pass.
    last_advance_until_decision_perf: Option<AdvanceUntilDecisionPerfMetrics>,
    /// Every `advance_until_decision` pass run by the dispatch currently in
    /// flight, cleared when a dispatch begins.
    ///
    /// `last_advance_until_decision_perf` is a single slot, so a dispatch that
    /// advances more than once — a resolved stack re-entering the loop, a
    /// subgame recursing — reports only its final pass, and a dispatch that
    /// never advances reports the *previous* call's pass as if it were its own.
    /// Reading a 120 s dispatch through that slot attributes 12 s of it and
    /// leaves the rest unexplained. This vector is what a diagnostics bundle
    /// needs for the time inside a dispatch to add up.
    dispatch_advance_until_decision_perfs: Vec<AdvanceUntilDecisionPerfMetrics>,
    /// Timing breakdown for the most recent dispatch-like engine call.
    last_dispatch_perf: Option<DispatchPerfMetrics>,
    snapshot_object_view_cache: Box<SnapshotObjectViewCache>,
    /// Hidden cards each player has seen, for presentation only.
    hidden_card_memory: HiddenCardMemory,
    #[cfg(target_arch = "wasm32")]
    snapshot_js_encoding_cache: SnapshotJsEncodingCache,
    manabrew_game_id: String,
    manabrew_human_players: Vec<bool>,
    manabrew_next_prompt_id: u32,
    manabrew_open_prompt: Option<ManabrewOpenPrompt>,
    /// Verified matches replicate every action through a signed transcript, so
    /// the adapter never answers or applies anything on its own: forced answers
    /// are reported as `forcedCommand` and translated responses are returned,
    /// not dispatched.
    manabrew_verified: bool,
    manabrew_forced_command: Option<UiCommand>,
    manabrew_holds: std::collections::BTreeMap<u8, ManabrewHold>,
    cached_snapshot: Option<CachedSnapshot>,
    defer_mana_options: bool,
    /// Set only while `dispatchForAutomation` builds its result: the caller
    /// reads the decision to auto-pass, so the snapshot omits presentation work.
    automation_snapshot: bool,
    mana_activation_inventory_cache: std::cell::RefCell<Option<(u64, Vec<ManaActivationOptionView>)>>,
}

#[derive(Debug, Clone, Serialize)]
struct RegistryPreloadStatus {
    loaded: usize,
    cursor: usize,
    total: usize,
    done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExternalCardSourceFile {
    #[serde(default)]
    canonical_name: String,
    #[serde(default)]
    aliases: Vec<ExternalCardAliasSource>,
    /// External card data fills gaps by default. Consumers must opt in before
    /// replacing a definition already available from the embedded registry or
    /// a source registered earlier in the session.
    #[serde(default)]
    replace_existing: bool,
    group: ExternalCardSourceGroup,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExternalCardAliasSource {
    alias: String,
    canonical: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum ExternalCardSourceGroup {
    Single {
        name: String,
        block: String,
        #[serde(default)]
        score: Option<f32>,
    },
    Linked {
        layout: String,
        combined_name: String,
        #[serde(default)]
        has_fuse: bool,
        faces: Vec<ExternalCardFaceSource>,
    },
    /// A dungeon card (CR 309). Dungeons begin outside the game, so their
    /// compiled definitions go to the engine's dungeon catalog rather than
    /// the card registry players build decks from.
    Dungeon { name: String, block: String },
    /// An Unfinity sticker sheet (CR 123.2). Sheets are not cards: their
    /// stickers go to the session's sticker-sheet catalog, from which each
    /// player's chosen sheets are made accessible at the start of a game.
    StickerSheet {
        name: String,
        #[serde(default)]
        name_stickers: Vec<String>,
        #[serde(default)]
        art_stickers: u32,
        #[serde(default)]
        rows: Vec<StickerRowSource>,
    },
}

/// One ticket row of a sticker sheet. Power/toughness rows carry their values;
/// ability rows carry a compiler block whose abilities the sticker grants.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StickerRowSource {
    index: usize,
    ticket_cost: u32,
    text: String,
    #[serde(default)]
    power: Option<i32>,
    #[serde(default)]
    toughness: Option<i32>,
    #[serde(default)]
    block: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExternalCardFaceSource {
    name: String,
    block: String,
    #[serde(default)]
    score: Option<f32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum ExternalCardSourcesInput {
    Single(ExternalCardSourceFile),
    Many(Vec<ExternalCardSourceFile>),
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExternalCardRegistrationSummary {
    loaded: usize,
    failed: Vec<ExternalCardRegistrationFailure>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExternalCardRegistrationFailure {
    name: String,
    error: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeckLoadResult {
    loaded: u32,
    failed: Vec<String>,
    failed_below_threshold: Vec<String>,
    failed_to_parse: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TestPositionSeedResult {
    player_index: u8,
    battlefield: Vec<String>,
    hand: Vec<String>,
    graveyard: Vec<String>,
    exile: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CardLoadDiagnostics {
    query: String,
    canonical_name: Option<String>,
    error: Option<String>,
    parse_error: Option<String>,
    oracle_text: Option<String>,
    compiled_text: Vec<String>,
    compiled_abilities: Vec<String>,
    semantic_score: Option<f32>,
    threshold_percent: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum CustomCardLayoutInput {
    #[default]
    Single,
    TransformLike,
    Transform,
    ModalDfc,
    Flip,
    Adventure,
    Omen,
    Split,
    Room,
    Aftermath,
    Prepare,
    Meld,
}

impl CustomCardLayoutInput {
    fn face_count(self) -> usize {
        match self {
            CustomCardLayoutInput::Single => 1,
            CustomCardLayoutInput::Meld => 3,
            CustomCardLayoutInput::TransformLike
            | CustomCardLayoutInput::Transform
            | CustomCardLayoutInput::ModalDfc
            | CustomCardLayoutInput::Flip
            | CustomCardLayoutInput::Omen
            | CustomCardLayoutInput::Room
            | CustomCardLayoutInput::Aftermath
            | CustomCardLayoutInput::Adventure
            | CustomCardLayoutInput::Split
            | CustomCardLayoutInput::Prepare => 2,
        }
    }

    fn linked_face_layout(self) -> ironsmith::card::LinkedFaceLayout {
        match self {
            // Adventures are linked by their spell subtype, not a DFC/split layout.
            CustomCardLayoutInput::Single
            | CustomCardLayoutInput::Meld
            | CustomCardLayoutInput::Omen
            | CustomCardLayoutInput::Adventure => {
                ironsmith::card::LinkedFaceLayout::None
            }
            CustomCardLayoutInput::TransformLike | CustomCardLayoutInput::Transform | CustomCardLayoutInput::ModalDfc => {
                ironsmith::card::LinkedFaceLayout::TransformLike
            }
            CustomCardLayoutInput::Flip => ironsmith::card::LinkedFaceLayout::Flip,
            CustomCardLayoutInput::Split | CustomCardLayoutInput::Room | CustomCardLayoutInput::Aftermath => ironsmith::card::LinkedFaceLayout::Split,
            CustomCardLayoutInput::Prepare => ironsmith::card::LinkedFaceLayout::Prepare,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CustomKeywordCounterDefinitionInput { name: String, reminder: String }

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct CustomCardFaceInput {
    name: String,
    /// Executable custom keyword identities; their rules are compiled from
    /// oracle_text independently of these names.
    #[serde(default)]
    custom_keyword_identities: Vec<String>,
    /// Custom keywords whose definition created this face's single generic
    /// optional or alternative payment ("a spell using <keyword>").
    #[serde(default)]
    custom_keyword_payments: Vec<String>,
    #[serde(default)]
    custom_keyword_counter_definitions: Vec<CustomKeywordCounterDefinitionInput>,
    /// Authored custom-mechanic surface, separate from its strictly compiled expansion.
    #[serde(default)]
    display_oracle_text: Option<String>,
    /// Immutable authored source, before custom mechanic expansion.
    #[serde(default)]
    original_printed_rules_text: Option<String>,
    #[serde(default)]
    mana_cost: Option<String>,
    #[serde(default)]
    color_indicator: Vec<String>,
    #[serde(default)]
    supertypes: Vec<String>,
    #[serde(default)]
    card_types: Vec<String>,
    #[serde(default)]
    subtypes: Vec<String>,
    #[serde(default)]
    oracle_text: String,
    #[serde(default)]
    power: Option<String>,
    #[serde(default)]
    toughness: Option<String>,
    #[serde(default)]
    loyalty: Option<u32>,
    #[serde(default)]
    defense: Option<u32>,
}

fn default_claim_enforcement() -> bool {
    true
}

#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
struct SuppliedCardDefinitionInput {
 #[serde(flatten)]metadata:serde_json::Map<String,serde_json::Value>,
 name:String,text:String,
 #[serde(default,alias="custom_keyword_identities")]custom_keyword_identities:Vec<String>,
 #[serde(default,alias="custom_keyword_payments")]custom_keyword_payments:Vec<String>,
 #[serde(default,alias="custom_subtypes")]custom_subtypes:Vec<ironsmith_core::custom_subtypes::CustomSubtypeDefinition>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CustomCardInput {
    #[serde(default)]
    supplied_card_definitions:Vec<SuppliedCardDefinitionInput>,
    #[serde(default)]
    custom_subtypes: Vec<ironsmith_core::custom_subtypes::CustomSubtypeDefinition>,
    #[serde(default = "default_claim_enforcement")]
    enforce_filter_claims: bool,
    #[serde(default = "default_claim_enforcement")]
    enforce_line_claims: bool,
    #[serde(default)]
    layout: CustomCardLayoutInput,
    #[serde(default)]
    has_fuse: bool,
    /// This draft is itself a custom token: it compiles as a token and is
    /// added to a zone as a token object.
    #[serde(default)]
    token: bool,
    /// Custom tokens the faces may create by name ("create two Bobble
    /// tokens", authored as "... tokens named Bobble"). Each compiles strictly
    /// as its own token and replaces the named token shape it is referenced by.
    #[serde(default)]
    custom_token_faces: Vec<CustomCardFaceInput>,
    #[serde(default)]
    faces: Vec<CustomCardFaceInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CounterSeedInput {
    kind: String,
    amount: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateCustomCardInput {
    draft: CustomCardInput,
    player_index: u8,
    zone_name: String,
    #[serde(default)]
    skip_triggers: bool,
    #[serde(default)]
    counter_seed: Option<CounterSeedInput>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CustomCardPreviewFace {
    name: String,
    mana_cost: Option<String>,
    color_indicator: Vec<String>,
    type_line: String,
    oracle_text: String,
    power: Option<String>,
    toughness: Option<String>,
    loyalty: Option<u32>,
    defense: Option<u32>,
    compiled_text: Vec<String>,
    compiled_abilities: Vec<String>,
    raw_compilation: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CustomCardPreviewResult {
    layout: CustomCardLayoutInput,
    has_fuse: bool,
    faces: Vec<CustomCardPreviewFace>,
    can_create: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CustomCardSeedResult {
    layout: CustomCardLayoutInput,
    has_fuse: bool,
    faces: Vec<CustomCardFaceInput>,
}

static AUTOCOMPLETE_CARD_NAMES: OnceLock<Vec<(String, String)>> = OnceLock::new();

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct MatchSetupInput {
    player_names: Vec<String>,
    starting_life: i32,
    seed: u64,
    #[serde(default)]
    format: MatchFormatInput,
    #[serde(default)]
    decks: Option<Vec<Vec<String>>>,
    #[serde(default)]
    sideboards: Option<Vec<Vec<String>>>,
    #[serde(default)]
    commanders: Option<Vec<Vec<String>>>,
    /// One planar deck per player, or one deck total for the communal-deck option.
    #[serde(default)]
    planar_decks: Option<Vec<Vec<PlanarCardInput>>>,
    /// Exactly one face-up Vanguard card per player, in player order.
    #[serde(default)]
    vanguards: Option<Vec<VanguardCardInput>>,
    /// One entry per player. Default/Commander Archenemy require exactly one
    /// nonempty scheme deck; Supervillain Rumble requires every entry nonempty.
    #[serde(default)]
    scheme_decks: Option<Vec<Vec<String>>>,
    /// Selected sideboard conspiracies per player. Agenda names remain private
    /// to their owner until the corresponding conspiracy is turned face up.
    #[serde(default)]
    conspiracies: Option<Vec<Vec<ConspiracyCardInput>>>,
    /// Explicit completed pools and product metadata for a trusted Commander
    /// Draft handoff. Drafted cards not selected for a deck stay out of game.
    #[serde(default)]
    commander_draft: Option<CommanderDraftSetupInput>,
    #[serde(default)]
    opening_hand_size: Option<usize>,
    #[serde(default)]
    hidden_deck_manifests: Option<Vec<HiddenDeckManifestInput>>,
    /// Public card lists (main deck, sideboard and commanders) of every seat in
    /// a hidden-deck match with open decklists. Only used to decide, identically
    /// on every peer, which seats get an owner draw reveal window (Miracle).
    /// Absent in closed-decklist matches: every hidden seat then gets one.
    #[serde(default)]
    public_decklists: Option<Vec<Vec<String>>>,
    /// CR 806/811 attack and range choices, valid for Free-for-All or
    /// Alternating Teams. Omitting them for Alternating Teams selects the
    /// recommended range of influence of 2.
    #[serde(default)]
    free_for_all: Option<FreeForAllOptionsInput>,
    /// CR 808 team blocks, each expressed in that team's chosen seat order.
    #[serde(default)]
    teams: Option<Vec<Vec<u8>>>,
    /// Seat that takes the first turn. Omitting it draws the starting player at
    /// random from the match RNG (CR 103.2), which is what a lobby wants; a
    /// fixture that needs a known first turn pins the seat instead. Formats
    /// that randomize seating choose their own starting seat and ignore this.
    #[serde(default)]
    starting_player: Option<u8>,
}

/// Optional companion selections are decoded separately from `MatchSetupInput`
/// so existing native setup fixtures remain source-compatible. The public
/// start/validation payload still accepts this as the camelCase `companions`
/// field alongside the ordinary match fields.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompanionSelectionsInput {
    #[serde(default)]
    companions: Option<Vec<Option<String>>>,
}

/// Sticker sheets each player brings (CR 103.2d / 123.2), decoded separately
/// from `MatchSetupInput` like companions. One list per player, in player
/// order; an empty or missing list means that player plays without stickers.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StickerSheetSelectionsInput {
    #[serde(default)]
    sticker_sheets: Option<Vec<Vec<String>>>,
}

impl MatchSetupInput {
    fn validate_multiplayer_profile(&self) -> Result<(), String> {
        let player_count = self.player_names.len();
        match self.format {
            MatchFormatInput::FreeForAll if player_count < 3 => {
                return Err("Free-for-All matches require at least three players".to_string());
            }
            MatchFormatInput::GrandMelee if player_count < 10 => {
                return Err("Grand Melee matches normally require at least ten players".to_string());
            }
            MatchFormatInput::SupervillainRumble if player_count < 3 => {
                return Err(
                    "Supervillain Rumble matches require at least three players".to_string()
                );
            }
            MatchFormatInput::ConspiracyDraft if player_count < 3 => {
                return Err("Conspiracy Draft games require at least three players".to_string());
            }
            MatchFormatInput::CommanderDraft if player_count < 3 => {
                return Err("Commander Draft games require at least three players".to_string());
            }
            _ => {}
        }
        if matches!(
            self.format,
            MatchFormatInput::TeamVsTeam
                | MatchFormatInput::Emperor
                | MatchFormatInput::TwoHeadedGiant
                | MatchFormatInput::AlternatingTeams
        ) {
            let teams = self
                .teams
                .as_ref()
                .ok_or_else(|| "this team format requires team blocks".to_string())?;
            if self.format == MatchFormatInput::TeamVsTeam
                && (teams.len() < 2 || teams.iter().any(Vec::is_empty))
            {
                return Err("Team vs. Team requires at least two nonempty teams".to_string());
            }
            if self.format == MatchFormatInput::Emperor {
                let team_size = teams.first().map(Vec::len).unwrap_or(0);
                if teams.len() < 2
                    || team_size < 3
                    || teams.iter().any(|team| team.len() != team_size)
                {
                    return Err(
                        "Emperor requires at least two equally sized teams of three or more"
                            .to_string(),
                    );
                }
            }
            if self.format == MatchFormatInput::TwoHeadedGiant {
                let team_size = teams.first().map(Vec::len).unwrap_or(0);
                if teams.len() != 2
                    || team_size < 2
                    || teams.iter().any(|team| team.len() != team_size)
                {
                    return Err(
                        "Two-Headed Giant requires exactly two equally sized teams of two or more"
                            .to_string(),
                    );
                }
            }
            if self.format == MatchFormatInput::AlternatingTeams {
                let team_size = teams.first().map(Vec::len).unwrap_or(0);
                if teams.len() < 2
                    || team_size == 0
                    || teams.iter().any(|team| team.len() != team_size)
                {
                    return Err(
                        "Alternating Teams requires at least two equally sized nonempty teams"
                            .to_string(),
                    );
                }
            }
            let configured = teams.iter().flatten().copied().collect::<Vec<_>>();
            let distinct = configured
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>();
            if configured.len() != player_count
                || distinct.len() != player_count
                || distinct
                    .iter()
                    .any(|player| usize::from(*player) >= player_count)
            {
                return Err("team blocks must contain every player index exactly once".to_string());
            }
        } else if self.teams.is_some() {
            return Err("teams may be supplied only for an explicit team-format match".to_string());
        }
        if !matches!(
            self.format,
            MatchFormatInput::FreeForAll | MatchFormatInput::AlternatingTeams
        ) && self.free_for_all.is_some()
        {
            return Err(
                "freeForAll options may be supplied only for Free-for-All or Alternating Teams"
                    .to_string(),
            );
        }
        if self.format == MatchFormatInput::FreeForAll
            && self
                .free_for_all
                .is_some_and(|options| options.deploy_creatures)
        {
            return Err("Free-for-All does not use the deploy creatures option".to_string());
        }
        if self.format == MatchFormatInput::CommanderDraft {
            if self.commander_draft.is_none() {
                return Err(
                    "Commander Draft setup requires completed card pools and product metadata"
                        .to_string(),
                );
            }
        } else if self.commander_draft.is_some() {
            return Err(
                "commanderDraft metadata may be supplied only for Commander Draft".to_string(),
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum FreeForAllAttackInput {
    Left,
    Right,
    #[default]
    MultiplePlayers,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct FreeForAllOptionsInput {
    #[serde(default)]
    attack: FreeForAllAttackInput,
    #[serde(default)]
    range_of_influence: Option<u8>,
    #[serde(default)]
    deploy_creatures: bool,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum CommanderDraftProductInput {
    #[default]
    CommanderLegends,
    CommanderMasters,
    BattleForBaldursGate,
    Other,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct CommanderDraftSetupInput {
    #[serde(default)]
    products: Vec<CommanderDraftProductInput>,
    card_pools: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum PlanarCardKindInput {
    Plane,
    Phenomenon,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlanarCardInput {
    name: String,
    #[serde(default)]
    kind: Option<PlanarCardKindInput>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct VanguardCardInput {
    name: String,
    hand_modifier: i32,
    life_modifier: i32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ConspiracyCardInput {
    name: String,
    #[serde(default)]
    agenda_names: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct HiddenDeckManifestInput {
    owner: u8,
    #[serde(default)]
    deck_count: usize,
    #[serde(default)]
    sideboard_count: usize,
    #[serde(default)]
    commander_count: usize,
    #[serde(default)]
    decklist_hash: String,
    #[serde(default)]
    commitment_root: String,
    #[serde(default)]
    slot_commitments: Vec<HiddenDeckSlotInput>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct HiddenDeckSlotInput {
    slot: u16,
    commitment: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RevealHiddenObjectInput {
    object_id: u64,
    card_name: String,
    #[serde(default)]
    slot: Option<u16>,
    #[serde(default)]
    commitment: Option<String>,
    #[serde(default)]
    recompute_decision: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RevealHiddenSlotInput {
    owner: u8,
    slot: u16,
    card_name: String,
    #[serde(default)]
    commitment: Option<String>,
    #[serde(default)]
    recompute_decision: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RevealHiddenPositionInput {
    owner: u8,
    #[serde(default)]
    object_id: Option<u64>,
    position: u16,
    original_slot: u16,
    card_name: String,
    #[serde(default)]
    position_commitment: Option<String>,
    #[serde(default)]
    commitment: Option<String>,
    #[serde(default)]
    recompute_decision: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RevealHiddenPositionsInput {
    #[serde(default)]
    reveals: Vec<RevealHiddenPositionInput>,
    #[serde(default)]
    recompute_decision: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranscriptRandomSeedsInput {
    #[serde(default)]
    seeds: Vec<String>,
    #[serde(default)]
    library_shuffles: Vec<TranscriptLibraryShuffleInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranscriptLibraryShuffleInput {
    owner: u8,
    #[serde(default)]
    before_order: Vec<u64>,
    #[serde(default)]
    after_order: Vec<u64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApplyHiddenLibraryShuffleInput {
    owner: u8,
    deck_hash: String,
    /// The verified ziffle deck order: index `p` is the object that sits at
    /// ziffle position `p` of `deck_hash`. It may cover only part of the
    /// current library (shuffle-then-reinsert tutors) and may name cards that
    /// left the library after the shuffle in the same action.
    #[serde(default)]
    after_order: Vec<u64>,
    /// When true (the default), the covered library cards are re-sequenced to
    /// the verified order. Callers pass false for a shuffle that a later shuffle
    /// or deterministic reorder in the same action superseded, so only its
    /// ziffle positions are published.
    #[serde(default)]
    enforce_library_order: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct HiddenCardOpeningExport {
    object_id: u64,
    owner: u8,
    slot: u16,
    card: String,
    commitment: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin_slot: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin_commitment: Option<String>,
    public_slot: Option<u16>,
    public_commitment: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct MatchValidationIssue {
    player_index: usize,
    player_name: String,
    section: String,
    card_name: String,
    error: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct MatchValidationResult {
    valid: bool,
    issues: Vec<MatchValidationIssue>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum MatchFormatInput {
    #[default]
    Normal,
    FreeForAll,
    GrandMelee,
    TeamVsTeam,
    Emperor,
    TwoHeadedGiant,
    AlternatingTeams,
    /// Normal constructed with the optional CR 407 ante variation enabled.
    Ante,
    Planechase,
    Vanguard,
    Archenemy,
    SupervillainRumble,
    ArchenemyCommander,
    ConspiracyDraft,
    CommanderDraft,
    Commander,
    /// Pauper EDH: Commander with 30 life and a 16 commander-damage loss.
    #[serde(alias = "paupercommander")]
    PauperCommander,
    Brawl,
}

impl MatchFormatInput {
    /// Commander proper and its Pauper EDH variant, which share every
    /// construction and setup rule except life total and commander damage.
    fn is_commander(self) -> bool {
        matches!(self, Self::Commander | Self::PauperCommander)
    }

    fn uses_commander_setup(self) -> bool {
        matches!(
            self,
            Self::Commander
                | Self::PauperCommander
                | Self::CommanderDraft
                | Self::Brawl
                | Self::ArchenemyCommander
        )
    }

    fn effective_starting_life(self, player_count: usize, requested: i32) -> i32 {
        match self {
            Self::Brawl if player_count == 2 => 25,
            Self::Brawl => 30,
            Self::Commander => 40,
            Self::PauperCommander => 30,
            Self::CommanderDraft => 40,
            Self::ArchenemyCommander => 40,
            Self::Archenemy | Self::SupervillainRumble => 20,
            Self::ConspiracyDraft => 20,
            Self::Vanguard => 20,
            Self::Normal
            | Self::FreeForAll
            | Self::GrandMelee
            | Self::TeamVsTeam
            | Self::Emperor
            | Self::TwoHeadedGiant
            | Self::AlternatingTeams
            | Self::Ante
            | Self::Planechase => requested,
        }
    }

    fn effective_opening_hand_size(self, requested: Option<usize>) -> usize {
        match self {
            Self::Commander
            | Self::PauperCommander
            | Self::CommanderDraft
            | Self::Vanguard
            | Self::Archenemy
            | Self::SupervillainRumble
            | Self::ArchenemyCommander => 7,
            Self::ConspiracyDraft => 7,
            Self::Normal
            | Self::FreeForAll
            | Self::GrandMelee
            | Self::TeamVsTeam
            | Self::Emperor
            | Self::TwoHeadedGiant
            | Self::AlternatingTeams
            | Self::Ante
            | Self::Planechase
            | Self::Brawl => requested.unwrap_or(7),
        }
    }

    fn commander_damage_loss_enabled(self) -> bool {
        self != Self::Brawl
    }

    fn commander_damage_loss_threshold(self) -> u32 {
        match self {
            Self::PauperCommander => 16,
            _ => ironsmith::game_state::DEFAULT_COMMANDER_DAMAGE_LOSS_THRESHOLD,
        }
    }
}

#[derive(Debug, Clone)]
struct PregameState {
    commander_color_choices: Vec<(PlayerId, ObjectId)>,
    player_order: Vec<PlayerId>,
    opening_hand_size: usize,
    opening_hand_sizes: HashMap<PlayerId, usize>,
    player_count: usize,
    format: MatchFormatInput,
    mulligans_taken: HashMap<PlayerId, u32>,
    used_opening_actions: HashSet<(ObjectId, usize)>,
    current_player_started_action: bool,
    chosen_setup: Option<ironsmith::pregame_setup::PregameSetupSession>,
    pending_chosen_exchange: Option<(PlayerId, ObjectId, String)>,
    pending_opening_entry: Option<Box<(OpeningEntry, DecisionContext)>>,
    chosen_deferred_shuffles: Vec<PlayerId>,
    source_setup_answers: Vec<ReplayDecisionAnswer>,
    source_setup_context: Option<DecisionContext>,
    source_setup_counters: Option<ironsmith::ids::IdCountersSnapshot>,
    stage: PregameStage,
}

#[derive(Debug, Clone)]
struct OpeningEntry {
    player: PlayerId,
    card_id: ObjectId,
    ability_index: usize,
    spec: ironsmith::static_abilities::PregameBeginOnBattlefieldSpec,
    id_counters: ironsmith::ids::IdCountersSnapshot,
    answers: Vec<ReplayDecisionAnswer>,
}

#[derive(Debug, Clone)]
struct PendingPregameHandExile {
    player: PlayerId,
    source: ObjectId,
    amount: usize,
}

#[derive(Debug, Clone)]
enum PregameStage {
    SourceSetupPrograms { queue: Vec<(PlayerId,ObjectId,usize)>, sticker_sheets: Vec<(PlayerId,Vec<String>)> },
    ChosenOutsideCards { queue: Vec<(PlayerId, String, Vec<(ObjectId, usize)>)>, sticker_sheets: Vec<(PlayerId, Vec<String>)> },
    MulliganDecision {
        undecided_players: Vec<PlayerId>,
        round_mulliganers: Vec<PlayerId>,
    },
    MulliganRedraws {
        queue: Vec<PlayerId>,
        mulliganers: Vec<PlayerId>,
    },
    BottomCards {
        queue: Vec<PlayerId>,
        pending_order: Option<(PlayerId, Vec<ObjectId>)>,
        ordered_bottom_cards: Vec<Vec<ObjectId>>,
        /// CR 103.5: bottoming is part of each mulligan, so after the
        /// mulliganing players bottom their cards they declare again.
        resume_mulligan_decision: Vec<PlayerId>,
    },
    OpeningActions {
        current_index: usize,
        pending_hand_exile: Option<PendingPregameHandExile>,
    },
    /// CR 103.2d: players with more sticker sheets than they may use choose,
    /// in turn order, which sheets are accessible this game.
    StickerSheets {
        queue: Vec<(PlayerId, Vec<String>)>,
    },
}

impl PregameState {
    #[cfg(test)]
    fn new(turn_order: &[PlayerId], opening_hand_size: usize, format: MatchFormatInput) -> Self {
        Self::new_with_hand_sizes(
            turn_order,
            opening_hand_size,
            turn_order
                .iter()
                .copied()
                .map(|player| (player, opening_hand_size))
                .collect(),
            format,
        )
    }

    fn new_with_hand_sizes(
        turn_order: &[PlayerId],
        opening_hand_size: usize,
        opening_hand_sizes: HashMap<PlayerId, usize>,
        format: MatchFormatInput,
    ) -> Self {
        Self {
            player_order: turn_order.to_vec(),
            opening_hand_size,
            opening_hand_sizes,
            player_count: turn_order.len(),
            format,
            mulligans_taken: HashMap::new(),
            used_opening_actions: HashSet::new(),
            current_player_started_action: false,
            chosen_setup: None,
            pending_chosen_exchange: None,
            pending_opening_entry: None,
            chosen_deferred_shuffles: Vec::new(),
            source_setup_answers: Vec::new(),
            commander_color_choices: Vec::new(),
            source_setup_context: None,
            source_setup_counters: None,
            stage: PregameStage::MulliganDecision {
                undecided_players: turn_order.to_vec(),
                round_mulliganers: Vec::new(),
            },
        }
    }

    fn free_mulligan_count(&self) -> u32 {
        // CR 103.5c / 800.6 / 903.12g: the first mulligan is free in a
        // multiplayer game and in any Brawl game. A two-player Planechase,
        // Conspiracy Draft or Commander game is an ordinary two-player game.
        u32::from(self.player_count > 2 || self.format == MatchFormatInput::Brawl)
    }

    fn cards_to_bottom(&self, player: PlayerId) -> usize {
        self.mulligans_taken
            .get(&player)
            .copied()
            .unwrap_or(0)
            .saturating_sub(self.free_mulligan_count()) as usize
    }

    fn can_take_mulligan(&self, player: PlayerId) -> bool {
        self.cards_to_bottom(player) < self.opening_hand_size_for(player)
    }

    fn opening_hand_size_for(&self, player: PlayerId) -> usize {
        self.opening_hand_sizes
            .get(&player)
            .copied()
            .unwrap_or(self.opening_hand_size)
    }
}

mod wasm_game_impl;
mod static_top_visibility;
mod hidden_card_memory;
use hidden_card_memory::HiddenCardMemory;
use static_top_visibility::StaticLibraryTopVisibilityWindow;
use wasm_game_impl::*;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod native_tests {
    use super::*;

    #[test]
    fn ordinary_multiplayer_and_brawl_pregames_have_one_free_mulligan() {
        let two_players = [PlayerId::from_index(0), PlayerId::from_index(1)];
        let three_players = [
            PlayerId::from_index(0),
            PlayerId::from_index(1),
            PlayerId::from_index(2),
        ];

        assert_eq!(
            PregameState::new(&two_players, 7, MatchFormatInput::Normal).free_mulligan_count(),
            0
        );
        assert_eq!(
            PregameState::new(&three_players, 7, MatchFormatInput::Normal).free_mulligan_count(),
            1
        );
        assert_eq!(
            PregameState::new(&two_players, 7, MatchFormatInput::Commander).free_mulligan_count(),
            0
        );
        assert_eq!(
            PregameState::new(&three_players, 7, MatchFormatInput::Commander).free_mulligan_count(),
            1
        );
        assert_eq!(
            PregameState::new(&two_players, 7, MatchFormatInput::Brawl).free_mulligan_count(),
            1
        );
    }

    // CR audit (reports/cr-complete-audit, rule 103.5).
    #[test]
    fn cr_103_5c_two_player_commander_first_mulligan_is_not_free() {
        let two_players = [PlayerId::from_index(0), PlayerId::from_index(1)];
        for format in [MatchFormatInput::Commander, MatchFormatInput::PauperCommander] {
            let mut pregame = PregameState::new(&two_players, 7, format);
            pregame.mulligans_taken.insert(two_players[0], 1);
            assert_eq!(
                pregame.cards_to_bottom(two_players[0]),
                1,
                "CR 103.5/103.5c: a two-player non-Brawl game has no free mulligan, so the first mulligan bottoms one card"
            );
        }
    }

    #[test]
    fn pregame_stops_mulligans_only_after_the_opening_hand_reaches_zero() {
        let alice = PlayerId::from_index(0);
        let players = [alice, PlayerId::from_index(1)];
        let mut pregame = PregameState::new(&players, 7, MatchFormatInput::Normal);

        pregame.mulligans_taken.insert(alice, 6);
        assert!(
            pregame.can_take_mulligan(alice),
            "the mulligan that produces a zero-card opening hand remains legal"
        );

        pregame.mulligans_taken.insert(alice, 7);
        assert!(
            !pregame.can_take_mulligan(alice),
            "no further mulligan is legal after the opening hand reaches zero"
        );
    }

    #[test]
    fn phyrexian_tower_action_surface_uses_compiled_cost_text() {
        let definition = ironsmith_registry_test::cards::definitions::phyrexian_tower();
        let lines = stack_display_lines_from_abilities(&definition.abilities, false);

        assert!(
            lines
                .iter()
                .any(|line| line.contains("Sacrifice a creature") && line.contains("Add {B}{B}")),
            "Phyrexian Tower sacrifice mana line should use compiled oracle text: {lines:?}"
        );
        assert!(
            lines.iter().all(|line| {
                !line.contains("Exile a creature") && !line.contains("Sacrifice a permanent")
            }),
            "Phyrexian Tower action lines should not expose raw tagged costs: {lines:?}"
        );
    }

    #[test]
    fn pregame_pass_actions_surface_decision_labels() {
        let game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);

        assert_eq!(
            describe_action(&game, &LegalAction::KeepOpeningHand).expect("fixture has complete replacement state"),
            "Keep hand"
        );
        assert_eq!(
            describe_action(&game, &LegalAction::ContinuePregame).expect("fixture has complete replacement state"),
            "Pregame"
        );
        assert_eq!(describe_action(&game, &LegalAction::BeginGame).expect("fixture has complete replacement state"), "Pregame");
    }

    #[test]
    fn select_object_view_exports_stable_identity_for_public_object() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let object_id = wasm.game.create_object_from_definition(
            &ironsmith_registry_test::cards::definitions::basic_forest(),
            alice,
            Zone::Battlefield,
        );
        let stable_id = wasm.game.object(object_id).expect("object").stable_id.0.0;
        let decision = DecisionContext::SelectObjects(
            ironsmith::decisions::context::SelectObjectsContext::new(
                alice,
                None,
                "Choose a permanent",
                vec![ironsmith::decisions::context::SelectableObject::new(
                    object_id, "Forest",
                )],
                1,
                Some(1),
            ),
        );

        let snapshot = GameSnapshot::from_game(
            &wasm.game,
            alice,
            Some(&decision),
            None,
            wasm.game_over.as_ref(),
            None,
            None,
            Vec::new(),
            None,
            wasm.is_cancelable(),
            None,
            0,
        );
        let candidates = match snapshot.decision.as_ref().expect("decision") {
            DecisionView::SelectObjects { candidates, .. } => candidates,
            other => panic!("expected select_objects, got {other:?}"),
        };

        assert_eq!(candidates[0].selection_identity, "stable_id");
        assert_eq!(candidates[0].stable_id, Some(stable_id));
        assert_eq!(candidates[0].reveal_policy, "none");
        assert!(candidates[0].hidden_ref.is_none());
    }

    #[test]
    fn select_object_view_exports_hidden_reference_for_hidden_card() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let hidden = wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Hand,
            7,
            "alice-hand-slot-7".to_string(),
        );
        let decision = DecisionContext::SelectObjects(
            ironsmith::decisions::context::SelectObjectsContext::new(
                alice,
                None,
                "Choose a hidden card",
                vec![ironsmith::decisions::context::SelectableObject::new(
                    hidden,
                    "Hidden card",
                )],
                1,
                Some(1),
            ),
        );

        let snapshot = GameSnapshot::from_game(
            &wasm.game,
            alice,
            Some(&decision),
            None,
            wasm.game_over.as_ref(),
            None,
            None,
            Vec::new(),
            None,
            wasm.is_cancelable(),
            None,
            0,
        );
        let candidates = match snapshot.decision.as_ref().expect("decision") {
            DecisionView::SelectObjects { candidates, .. } => candidates,
            other => panic!("expected select_objects, got {other:?}"),
        };
        let hidden_ref = candidates[0].hidden_ref.as_ref().expect("hidden ref");

        assert_eq!(candidates[0].selection_identity, "hidden_reference");
        assert_eq!(candidates[0].stable_id, None);
        assert_eq!(hidden_ref.owner, Some(alice.0));
        assert_eq!(hidden_ref.zone.as_deref(), Some("hand"));
        assert_eq!(hidden_ref.slot, Some(7));
        assert_eq!(hidden_ref.commitment.as_deref(), Some("alice-hand-slot-7"));
        assert!(candidates[0].name.eq_ignore_ascii_case("hidden card"));
    }

    #[test]
    fn select_object_view_refreshes_hydrated_private_card_placeholder_for_its_owner() {
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let hidden = wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Hand,
            7,
            "alice-hand-slot-7".to_string(),
        );
        let decision = DecisionContext::SelectObjects(
            ironsmith::decisions::context::SelectObjectsContext::new(
                alice,
                None,
                "Choose a card to put on the bottom of your library",
                vec![ironsmith::decisions::context::SelectableObject::new(
                    hidden,
                    "Hidden Card",
                )],
                1,
                Some(1),
            ),
        );
        let choices = |game: &GameState, perspective| {
            match DecisionView::from_context(game, &decision, perspective, None, None) {
                DecisionView::SelectObjects { candidates, .. } => candidates,
                other => panic!("expected select_objects, got {other:?}"),
            }
        };
        assert!(choices(&wasm.game, alice)[0].name.eq_ignore_ascii_case("hidden card"));

        wasm.game
            .reveal_hidden_card_with_definition(
                hidden,
                &ironsmith_registry_test::cards::definitions::basic_forest(),
            )
            .expect("owner privately opens the hand card");

        let own = choices(&wasm.game, alice);
        assert_eq!(own[0].name, "Forest");
        assert_eq!(own[0].id, hidden.0);
        assert_eq!(own[0].selection_identity, "hidden_reference");
        assert_eq!(own[0].hidden_ref.as_ref().unwrap().slot, Some(7));
        let opponent = choices(&wasm.game, bob);
        assert!(opponent[0].name.eq_ignore_ascii_case("hidden card"));
        assert_ne!(opponent[0].id, hidden.0);
        assert_eq!(opponent[0].selection_identity, "hidden_reference");
    }

    #[test]
    fn select_object_view_preserves_custom_visible_choice_labels() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let object = wasm.game.create_object_from_definition(
            &ironsmith_registry_test::cards::definitions::basic_forest(),
            alice,
            Zone::Battlefield,
        );
        let choice = object_choice_view(
            &wasm.game,
            object,
            "Forest (already selected)",
            true,
            true,
            SelectionIdentity::ObjectId,
            SelectionRevealPolicy::None,
            0,
        );
        assert_eq!(choice.name, "Forest (already selected)");
    }

    #[test]
    fn select_object_command_normalizes_stable_and_hidden_refs_to_legal_candidates() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let public_object = wasm.game.create_object_from_definition(
            &ironsmith_registry_test::cards::definitions::basic_forest(),
            alice,
            Zone::Battlefield,
        );
        let stable_id = wasm
            .game
            .object(public_object)
            .expect("public object")
            .stable_id
            .0
            .0;
        let hidden = wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Hand,
            4,
            "alice-hidden-slot-4".to_string(),
        );
        let ctx = ironsmith::decisions::context::SelectObjectsContext::new(
            alice,
            None,
            "Choose an object",
            vec![
                ironsmith::decisions::context::SelectableObject::new(public_object, "Forest"),
                ironsmith::decisions::context::SelectableObject::new(hidden, "Hidden card"),
            ],
            1,
            Some(1),
        );

        let by_stable = normalize_select_object_choice_ids(
            &wasm.game,
            &ctx,
            &[999_999],
            &[Some(stable_id)],
            &[],
        )
        .expect("stable id should remap");
        assert_eq!(by_stable, vec![public_object.0]);

        let by_hidden = normalize_select_object_choice_ids(
            &wasm.game,
            &ctx,
            &[999_999],
            &[],
            &[Some(HiddenObjectRef {
                owner: Some(alice.0),
                zone: Some("hand".to_string()),
                slot: Some(4),
                commitment: Some("alice-hidden-slot-4".to_string()),
                public_slot: None,
                public_commitment: None,
            })],
        )
        .expect("hidden ref should remap");
        assert_eq!(by_hidden, vec![hidden.0]);

        wasm.game.set_hidden_card_info(
            hidden,
            ironsmith::game_state::HiddenCardInfo {
                incarnation: Some(0),
                owner: alice,
                zone: Zone::Hand,
                slot: 4,
                commitment: "alice-private-slot-4".to_string(),
                origin_slot: None,
                origin_commitment: None,
                public_slot: Some(8),
                public_commitment: Some("alice-public-position-8".to_string()),
            },
        );
        let by_public_commitment = normalize_select_object_choice_ids(
            &wasm.game,
            &ctx,
            &[999_999],
            &[],
            &[Some(HiddenObjectRef {
                owner: Some(alice.0),
                zone: Some("hand".to_string()),
                slot: Some(4),
                commitment: Some("alice-public-position-8".to_string()),
                public_slot: None,
                public_commitment: None,
            })],
        )
        .expect("hidden ref commitment should match public commitment");
        assert_eq!(by_public_commitment, vec![hidden.0]);
    }

    #[test]
    fn crypto_requirements_open_unknown_public_moves_before_execution() {
        for destination in [Zone::Graveyard, Zone::Exile, Zone::Battlefield,
            Zone::Stack, Zone::Command, Zone::Ante] {
            let mut wasm = WasmGame::new();
            wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
            let alice = PlayerId::from_index(0);
            let original = wasm.game.create_hidden_card_placeholder(
                alice, Zone::Library, 9, "ziffle:initial:9".to_string(),
            );
            let before = wasm.capture_crypto_audit_state();
            let moved = wasm.game.move_object_by_effect(original, destination).unwrap();
            wasm.update_crypto_requirements_from(before.clone());
            let opening = wasm.last_crypto_requirements.iter().find(|requirement| {
                requirement.requirement_type == "public_open"
            }).expect("unknown cards still require public disclosure");
            assert_eq!(opening.object_id, Some(moved.0));
            assert_eq!(opening.card, None);
            assert_eq!(opening.timing, None, "applied requirements keep post timing");
            assert_eq!(opening.from.as_deref(), Some("library"));
            let mut preview = wasm.last_crypto_requirements.clone();
            prepare_preview_public_move_openings(&mut preview, &before);
            let preview_opening = preview.iter().find(|requirement| {
                requirement.requirement_type == "public_open"
            }).unwrap();
            assert_eq!(preview_opening.timing.as_deref(), Some("pre"));
            assert_eq!(preview_opening.object_id, Some(original.0));
            assert_eq!(preview_opening.commitment.as_deref(), Some("ziffle:initial:9"));
            assert_eq!(preview_opening.origin_slot, opening.origin_slot);
            assert_eq!(preview_opening.origin_commitment, opening.origin_commitment);
        }
    }

    #[test]
    fn crypto_requirements_keep_private_moves_out_of_public_openings() {
        let before = HiddenAuditCard {
            object_id: ObjectId::from_raw(1), owner: PlayerId::from_index(0),
            zone: Zone::Library, slot: 4, commitment: "ziffle:initial:4".to_string(),
            origin_slot: Some(4), origin_commitment: Some("ziffle:initial:4".to_string()),
            public_slot: Some(4), public_commitment: Some("ziffle:initial:4".to_string()),
            card: None, face_down: false, foretold: false,
        };
        for (zone, face_down, foretold) in [
            (Zone::Hand, false, false), (Zone::Library, false, false),
            (Zone::OutsideGame, false, false), (Zone::Exile, true, true),
            (Zone::Exile, true, false), (Zone::Battlefield, true, false),
            (Zone::Stack, true, false),
        ] {
            for known in [false, true] {
                let after = HiddenAuditCard {
                    object_id: ObjectId::from_raw(2), zone, face_down, foretold,
                    card: known.then(|| "Mountain".to_string()), ..before.clone()
                };
                let mut requirements = Vec::new();
                push_hidden_move_requirements(&mut requirements, &mut HashSet::new(),
                    &before, &after, "private movement");
                assert!(!requirements.iter().any(|requirement| {
                    requirement.requirement_type == "public_open"
                }), "private {zone:?} move must not reveal a known={known} card");
                assert_eq!(requirements.iter().any(|requirement| {
                    requirement.requirement_type == "private_open"
                }), zone == Zone::Hand);
            }
        }
    }

    #[test]
    fn crypto_requirements_public_move_authorization_is_independent_of_private_knowledge() {
        let hidden = HiddenAuditCard {
            object_id: ObjectId::from_raw(12), owner: PlayerId::from_index(0),
            zone: Zone::Library, slot: 9, commitment: "ziffle:initial:9".to_string(),
            origin_slot: Some(9), origin_commitment: Some("ziffle:initial:9".to_string()),
            public_slot: Some(9), public_commitment: Some("ziffle:initial:9".to_string()),
            card: None, face_down: false, foretold: false,
        };
        let known = HiddenAuditCard {
            slot: 2, commitment: "salted-manifest-slot-2".to_string(),
            card: Some("Mountain".to_string()), ..hidden.clone()
        };
        let mut previews = Vec::new();
        for card in [hidden, known] {
            let mut before = CryptoAuditState::default();
            before.hidden_by_id.insert(card.object_id, card.clone());
            let moved = HiddenAuditCard {
                object_id: ObjectId::from_raw(42), zone: Zone::Graveyard, ..card.clone()
            };
            let mut requirements = Vec::new();
            push_hidden_move_requirements(&mut requirements, &mut HashSet::new(),
                &card, &moved, "mill");
            prepare_preview_public_move_openings(&mut requirements, &before);
            previews.push(requirements.into_iter().find(|req| req.requirement_type == "public_open").unwrap());
        }
        assert_eq!(previews[0].id, previews[1].id);
        assert_eq!(previews[0].slot, previews[1].slot);
        assert_eq!(previews[0].commitment, previews[1].commitment);
        assert_eq!(previews[0].object_id, previews[1].object_id);
        assert_eq!(previews[0].timing, previews[1].timing);
        assert_eq!(previews[1].slot, Some(9));
        assert_eq!(previews[1].commitment.as_deref(), Some("ziffle:initial:9"));
    }

    #[test]
    fn crypto_requirements_include_static_public_top_library_opening() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);

        let lantern = ironsmith::cards::builders::CardDefinitionBuilder::new(
            CardId::new(),
            "Lantern of Insight Variant",
        )
        .card_types(vec![CardType::Artifact])
        .with_ability(ironsmith::ability::Ability::static_ability(
            ironsmith::static_abilities::StaticAbility::all_players_look_at_top_cards_of_libraries(
            ),
        ))
        .build();
        wasm.game
            .create_object_from_definition(&lantern, alice, Zone::Battlefield);
        let hidden_top = wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Library,
            0,
            "alice-library-top-commitment".to_string(),
        );

        let before = wasm.capture_crypto_audit_state();
        wasm.update_crypto_requirements_from(before);

        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "public_view_window"
                && requirement.owner == alice.index() as u8
                && requirement.zone == "library"
                && requirement.count == Some(1)
        }));
        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "public_open"
                && requirement.owner == alice.index() as u8
                && requirement.zone == "library"
                && requirement.object_id == Some(hidden_top.0)
                && requirement.commitment.as_deref() == Some("alice-library-top-commitment")
        }));
    }

    #[test]
    fn crypto_requirements_include_static_private_own_top_library_opening() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);

        let future_sight = ironsmith::cards::builders::CardDefinitionBuilder::new(
            CardId::new(),
            "Future Sight Variant",
        )
        .card_types(vec![CardType::Enchantment])
        .with_ability(ironsmith::ability::Ability::static_ability(
            ironsmith::static_abilities::StaticAbility::look_at_top_card_of_library(),
        ))
        .build();
        wasm.game
            .create_object_from_definition(&future_sight, alice, Zone::Battlefield);
        let hidden_top = wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Library,
            0,
            "alice-private-top-commitment".to_string(),
        );

        let before = wasm.capture_crypto_audit_state();
        wasm.update_crypto_requirements_from(before);

        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "private_view_window"
                && requirement.owner == alice.index() as u8
                && requirement.viewer == Some(alice.index() as u8)
                && requirement.zone == "library"
                && requirement.count == Some(1)
        }));
        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "private_open"
                && requirement.owner == alice.index() as u8
                && requirement.viewer == Some(alice.index() as u8)
                && requirement.zone == "library"
                && requirement.object_id == Some(hidden_top.0)
                && requirement.commitment.as_deref() == Some("alice-private-top-commitment")
        }));
    }

    #[test]
    fn crypto_requirements_include_static_public_hand_openings() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let telepathy = ironsmith::cards::builders::CardDefinitionBuilder::new(
            CardId::new(),
            "Telepathy Variant",
        )
        .card_types(vec![CardType::Enchantment])
        .with_ability(ironsmith::ability::Ability::static_ability(
            ironsmith::static_abilities::StaticAbility::opponents_play_with_hands_revealed(),
        ))
        .build();
        wasm.game
            .create_object_from_definition(&telepathy, alice, Zone::Battlefield);
        let hidden_hand = wasm.game.create_hidden_card_placeholder(
            bob,
            Zone::Hand,
            4,
            "bob-hand-commitment".to_string(),
        );

        let before = wasm.capture_crypto_audit_state();
        wasm.update_crypto_requirements_from(before);

        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "public_view_window"
                && requirement.owner == bob.index() as u8
                && requirement.zone == "hand"
                && requirement.count == Some(1)
        }));
        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "public_open"
                && requirement.owner == bob.index() as u8
                && requirement.zone == "hand"
                && requirement.object_id == Some(hidden_hand.0)
                && requirement.commitment.as_deref() == Some("bob-hand-commitment")
        }));
    }

    #[test]
    fn crypto_requirements_public_open_revealed_hidden_card_moved_to_exile() {
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        let alice = PlayerId::from_index(0);
        let hidden_hand_card = wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Hand,
            3,
            "alice-hidden-hand-commitment".to_string(),
        );
        let definition = ironsmith_registry_test::cards::definitions::ornithopter();
        wasm.registry.register(definition.clone());
        wasm.game
            .reveal_hidden_card_with_definition(hidden_hand_card, &definition)
            .expect("hidden hand card should reveal locally");

        let before = wasm.capture_crypto_audit_state();
        let exiled_id = wasm
            .game
            .move_object_by_effect(hidden_hand_card, Zone::Exile)
            .expect("hidden hand card should move to exile");
        wasm.update_crypto_requirements_from(before);

        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "public_open"
                && requirement.owner == alice.index() as u8
                && requirement.zone == "face_down_exile"
                && requirement.object_id == Some(exiled_id.0)
                && requirement.commitment.as_deref() == Some("alice-hidden-hand-commitment")
                && requirement.card.as_deref() == Some("Ornithopter")
        }));
    }

    #[test]
    fn crypto_requirements_track_revealed_card_returned_to_hidden_hand() {
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        let bob = PlayerId::from_index(1);
        let hidden_hand_card = wasm.game.create_hidden_card_placeholder(
            bob,
            Zone::Hand,
            5,
            "bob-hidden-hand-commitment".to_string(),
        );
        let definition = ironsmith_registry_test::cards::definitions::ornithopter();
        wasm.game
            .reveal_hidden_card_with_definition(hidden_hand_card, &definition)
            .expect("hidden hand card should reveal locally");
        let battlefield_id = wasm
            .game
            .move_object_by_effect(hidden_hand_card, Zone::Battlefield)
            .expect("revealed card should move to the battlefield");

        let before = wasm.capture_crypto_audit_state();
        let returned_id = wasm
            .game
            .move_object_by_effect(battlefield_id, Zone::Hand)
            .expect("public battlefield card should return to hand");
        wasm.update_crypto_requirements_from(before);

        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "hidden_move"
                && requirement.owner == bob.index() as u8
                && requirement.zone == "hand"
                && requirement.object_id == Some(returned_id.0)
                && requirement.commitment.as_deref() == Some("bob-hidden-hand-commitment")
                && requirement.from.as_deref() == Some("face_down_permanent")
                && requirement.to.as_deref() == Some("hand")
        }));
        assert!(!wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "private_open"
                && requirement.owner == bob.index() as u8
                && requirement.object_id == Some(returned_id.0)
        }));
    }

    #[test]
    fn crypto_requirements_include_decision_hidden_card_public_openings() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let hidden_exiled = wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Exile,
            0,
            "alice-exile-decision-commitment".to_string(),
        );
        let source = ObjectId::from_raw(77);
        let ctx = DecisionContext::Boolean(
            ironsmith::decisions::context::BooleanContext::new(
                alice,
                Some(source),
                "Put Hidden Card into your hand?",
            )
            .with_hidden_card_view(
                vec![hidden_exiled],
                DecisionHiddenCardVisibility::Public,
                "Inspect hidden card for decision",
            ),
        );
        let before = wasm.capture_crypto_audit_state();
        let mut replay = WasmReplayDecisionMaker::new(&[]);
        replay.capture_once_for_game(&wasm.game, ctx);
        let (_pending, viewed_cards, audit_views, _) = replay.finish();
        wasm.active_viewed_cards = viewed_cards;
        wasm.active_audit_viewed_cards = audit_views;

        wasm.update_crypto_requirements_from(before);

        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "public_view_window"
                && requirement.owner == alice.index() as u8
                && requirement.zone == "face_down_exile"
                && requirement.count == Some(1)
        }));
        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "public_open"
                && requirement.owner == alice.index() as u8
                && requirement.zone == "face_down_exile"
                && requirement.object_id == Some(hidden_exiled.0)
                && requirement.commitment.as_deref() == Some("alice-exile-decision-commitment")
        }));
    }

    fn private_face_down_exile_view_requirements(
        owner_may_look: bool,
    ) -> Vec<CryptoRequirementView> {
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        // Bob exiled Alice's card face down (Gonti, Praetor's Grasp).
        let exiled = wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Exile,
            0,
            "alice-face-down-exile-commitment".to_string(),
        );
        wasm.game.set_face_down(exiled);
        wasm.game.grant_face_down_exile_view(exiled, bob);
        if owner_may_look {
            wasm.game.grant_face_down_exile_view(exiled, alice);
        }
        let ctx = DecisionContext::Boolean(
            ironsmith::decisions::context::BooleanContext::new(
                bob,
                Some(ObjectId::from_raw(77)),
                "Cast the exiled card?",
            )
            .with_hidden_card_view(
                vec![exiled],
                DecisionHiddenCardVisibility::PrivateToDecisionPlayer,
                "Look at the face-down exiled card",
            ),
        );
        let before = wasm.capture_crypto_audit_state();
        let mut replay = WasmReplayDecisionMaker::new(&[]);
        replay.capture_once_for_game(&wasm.game, ctx);
        let (_pending, viewed_cards, audit_views, _) = replay.finish();
        wasm.active_viewed_cards = viewed_cards;
        wasm.active_audit_viewed_cards = audit_views;
        wasm.update_crypto_requirements_from(before);
        wasm.last_crypto_requirements
            .iter()
            .filter(|requirement| {
                matches!(
                    requirement.requirement_type.as_str(),
                    "private_view_window" | "private_open"
                ) && requirement.owner == alice.index() as u8
                    && requirement.viewer == Some(bob.index() as u8)
                    && requirement.zone == "face_down_exile"
            })
            .cloned()
            .collect()
    }

    #[test]
    fn private_view_of_card_owner_may_not_look_at_is_owner_blind() {
        let requirements = private_face_down_exile_view_requirements(false);
        for kind in ["private_view_window", "private_open"] {
            let requirement = requirements
                .iter()
                .find(|requirement| requirement.requirement_type == kind)
                .unwrap_or_else(|| panic!("missing {kind} for the viewer"));
            assert!(requirement.owner_blind, "{kind} must route to the viewer");
            let json = serde_json::to_value(requirement).expect("requirement serializes");
            assert_eq!(json["ownerBlind"], serde_json::Value::Bool(true));
        }
    }

    #[test]
    fn private_view_of_card_owner_may_look_at_stays_owner_produced() {
        let requirements = private_face_down_exile_view_requirements(true);
        assert!(!requirements.is_empty());
        for requirement in &requirements {
            assert!(!requirement.owner_blind);
            let json = serde_json::to_value(requirement).expect("requirement serializes");
            assert!(json.get("ownerBlind").is_none());
        }
    }

    #[test]
    fn face_down_control_change_opens_the_card_for_each_new_viewer() {
        use ironsmith::game_state::{PlayerControlDuration, PlayerControlStart};
        let mut wasm = WasmGame::new();
        wasm.initialize_empty_match(["Owner", "Controller", "Controlling player", "Bystander"]
            .map(String::from).to_vec(), 20, 1);
        let [owner, controller, controlling_player] = [0, 1, 2].map(PlayerId::from_index);
        let card = wasm.game.create_hidden_card_placeholder(
            owner, Zone::Battlefield, 0, "sealed-permanent".into(),
        );
        assert!(wasm.game.set_face_down(card));
        let before = wasm.capture_crypto_audit_state();
        wasm.game.set_current_controller(card, controller).unwrap();
        wasm.game.add_player_control(controlling_player, controller,
            PlayerControlStart::Immediate, PlayerControlDuration::UntilEndOfTurn, None);
        wasm.update_crypto_requirements_from(before);
        for kind in ["private_open", "private_view_window"] {
            let grants: Vec<_> = wasm.last_crypto_requirements.iter()
                .filter(|req| req.requirement_type == kind).collect();
            assert_eq!(grants.iter().map(|req| req.viewer).collect::<Vec<_>>(), [Some(1), Some(2)]);
            assert_ne!(grants[0].id, grants[1].id);
            assert!(grants.iter().all(|req| req.owner == 0 && req.owner_blind
                && req.card.is_none() && req.zone == "face_down_permanent"));
        }
        assert!(!wasm.last_crypto_requirements.iter().any(|req| req.requirement_type == "public_open"));

        let before = wasm.capture_crypto_audit_state();
        wasm.update_crypto_requirements_from(before);
        assert!(wasm.last_crypto_requirements.is_empty());
    }

    #[test]
    fn controlled_player_decision_views_share_only_in_game_information() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let hand_card = wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Hand,
            0,
            "alice-hand-control-probe".to_string(),
        );
        let sideboard_card =
            ironsmith::card::CardBuilder::new(CardId::from_raw(90_203), "Alice's Sideboard Secret")
                .build();
        let sideboard_id =
            wasm.game
                .create_object_from_card(&sideboard_card, alice, Zone::OutsideGame);
        wasm.game.add_player_control(
            bob,
            alice,
            ironsmith::game_state::PlayerControlStart::Immediate,
            ironsmith::game_state::PlayerControlDuration::UntilEndOfTurn,
            None,
        );

        let hand_ctx = DecisionContext::Boolean(
            ironsmith::decisions::context::BooleanContext::new(alice, None, "Use the hand card?")
                .with_hidden_card_view(
                    vec![hand_card],
                    DecisionHiddenCardVisibility::PrivateToDecisionPlayer,
                    "Inspect hand card",
                ),
        );
        let mut replay = WasmReplayDecisionMaker::new(&[]);
        replay.capture_once_for_game(&wasm.game, hand_ctx);
        let (_, active, audit, _) = replay.finish();
        assert_eq!(active.expect("active hand view").viewer, alice);
        assert!(audit.iter().any(|view| view.viewer == alice));
        assert!(audit.iter().any(|view| view.viewer == bob));

        let outside_ctx = DecisionContext::Boolean(
            ironsmith::decisions::context::BooleanContext::new(
                alice,
                None,
                "Use the sideboard card?",
            )
            .with_hidden_card_view(
                vec![sideboard_id],
                DecisionHiddenCardVisibility::PrivateToDecisionPlayer,
                "Inspect outside-game card",
            ),
        );
        let mut replay = WasmReplayDecisionMaker::new(&[]);
        replay.capture_once_for_game(&wasm.game, outside_ctx);
        let (_, active, audit, _) = replay.finish();
        assert_eq!(active.expect("active sideboard view").viewer, alice);
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0].viewer, alice);

        let library_card = wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Library,
            1,
            "alice-library-control-probe".to_string(),
        );
        assert!(!object_visible_to_perspective(
            &wasm.game,
            alice,
            None,
            library_card
        ));
        assert!(!object_visible_to_perspective(
            &wasm.game,
            bob,
            None,
            library_card
        ));
        let library_view = ActiveViewedCards {
            acknowledged_by: Vec::new(),
            viewer: alice,
            subject: alice,
            zone: Zone::Library,
            cards: vec![library_card],
            card_stable_ids: stable_ids_for_viewed_cards(&wasm.game, &[library_card]),
            public: false,
            source: None,
            description: "Inspect library card".to_string(),
        };
        assert!(object_visible_to_perspective(
            &wasm.game,
            alice,
            Some(&library_view),
            library_card
        ));
        assert!(object_visible_to_perspective(
            &wasm.game,
            bob,
            Some(&library_view),
            library_card
        ));

        let future_sight = ironsmith::cards::builders::CardDefinitionBuilder::new(
            CardId::from_raw(90_204),
            "Future Sight Variant",
        )
        .card_types(vec![CardType::Enchantment])
        .with_ability(ironsmith::ability::Ability::static_ability(
            ironsmith::static_abilities::StaticAbility::look_at_top_card_of_library(),
        ))
        .build();
        wasm.game
            .create_object_from_definition(&future_sight, alice, Zone::Battlefield);
        let before = wasm.capture_crypto_audit_state();
        wasm.update_crypto_requirements_from(before);
        for viewer in [alice, bob] {
            assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
                requirement.requirement_type == "private_view_window"
                    && requirement.owner == alice.index() as u8
                    && requirement.viewer == Some(viewer.index() as u8)
                    && requirement.zone == "library"
            }));
        }
    }

    #[test]
    fn decision_description_names_visible_hidden_card_views() {
        let mut game = GameState::new(vec!["Alice".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let hidden_exiled = game.create_hidden_card_placeholder(
            alice,
            Zone::Exile,
            0,
            "alice-exile-decision-commitment".to_string(),
        );
        let definition =
            ironsmith::cards::builders::CardDefinitionBuilder::new(CardId::new(), "Tainted Pact")
                .card_types(vec![CardType::Instant])
                .build();
        game.reveal_hidden_card_with_definition(hidden_exiled, &definition)
            .expect("hidden card should reveal in test state");
        let ctx = DecisionContext::Boolean(
            ironsmith::decisions::context::BooleanContext::new(
                alice,
                None,
                "Put Hidden Card into your hand?",
            )
            .with_hidden_card_view(
                vec![hidden_exiled],
                DecisionHiddenCardVisibility::PrivateToDecisionPlayer,
                "Inspect hidden card for decision",
            ),
        );
        let viewed_cards = ActiveViewedCards {
            acknowledged_by: Vec::new(),
            viewer: alice,
            subject: alice,
            zone: Zone::Exile,
            cards: vec![hidden_exiled],
            card_stable_ids: stable_ids_for_viewed_cards(&game, &[hidden_exiled]),
            public: false,
            source: None,
            description: "Inspect hidden card for decision".to_string(),
        };

        let view = DecisionView::from_context(&game, &ctx, alice, Some(&viewed_cards), None);

        match view {
            DecisionView::SelectOptions { description, .. } => {
                assert_eq!(description, "Put Tainted Pact into your hand?");
            }
            other => panic!("expected select options view, got {other:?}"),
        }
    }

    #[test]
    fn viewed_card_snapshots_follow_stable_identity_when_object_id_is_stale() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let revealed_card =
            ironsmith::card::CardBuilder::new(CardId::from_raw(90_202), "Bob's Stable Secret")
                .card_types(vec![CardType::Instant])
                .build();
        let revealed_id = wasm
            .game
            .create_object_from_card(&revealed_card, bob, Zone::Hand);
        let stale_unrelated_id = ObjectId::from_raw(revealed_id.0.saturating_add(10_000));
        wasm.active_viewed_cards = Some(ActiveViewedCards {
            acknowledged_by: Vec::new(),
            viewer: alice,
            subject: bob,
            zone: Zone::Hand,
            cards: vec![stale_unrelated_id],
            card_stable_ids: stable_ids_for_viewed_cards(&wasm.game, &[revealed_id]),
            public: false,
            source: None,
            description: "Inspect hidden card for decision".to_string(),
        });

        let snapshot = GameSnapshot::from_game(
            &wasm.game,
            alice,
            wasm.pending_decision.as_ref(),
            None,
            wasm.game_over.as_ref(),
            None,
            wasm.active_resolving_stack_object.clone(),
            Vec::new(),
            wasm.active_viewed_cards.as_ref(),
            wasm.is_cancelable(),
            None,
            0,
        );

        let viewed_cards = snapshot
            .viewed_cards
            .as_ref()
            .expect("view should resolve through the card's stable id");
        assert_eq!(viewed_cards.card_ids, vec![revealed_id.0]);
        assert_eq!(viewed_cards.cards[0].name, "Bob's Stable Secret");
        assert_eq!(
            snapshot.players[bob.index()].hand_cards[0].name,
            "Bob's Stable Secret"
        );
    }

    #[test]
    fn crypto_requirements_include_journaled_library_shuffle() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        wasm.game
            .create_hidden_card_placeholder(alice, Zone::Library, 0, "slot-0".to_string());
        wasm.game
            .create_hidden_card_placeholder(alice, Zone::Library, 1, "slot-1".to_string());
        wasm.game
            .create_hidden_card_placeholder(alice, Zone::Library, 2, "slot-2".to_string());

        let before = wasm.capture_crypto_audit_state();
        wasm.game.shuffle_player_library(alice);
        wasm.update_crypto_requirements_from(before);

        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "verifiable_shuffle"
                && requirement.owner == alice.index() as u8
                && requirement.zone == "library"
                && requirement
                    .before_order
                    .as_ref()
                    .is_some_and(|order| order.len() == 3)
                && requirement
                    .after_order
                    .as_ref()
                    .is_some_and(|order| order.len() == 3)
        }));
    }

    #[test]
    fn crypto_requirements_include_journaled_fair_random_output() {
        let mut wasm = WasmGame::new();
        let before = wasm.capture_crypto_audit_state();
        let mut values = vec![1, 2, 3, 4];

        wasm.game.shuffle_slice(&mut values);
        wasm.update_crypto_requirements_from(before);

        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "fair_random"
                && requirement.zone == "game"
                && requirement.count == Some(1)
                && requirement.random_count_before == Some(0)
                && requirement.random_count_after == Some(1)
        }));
    }

    #[test]
    fn crypto_requirements_include_hidden_order_update_for_nonrandom_library_reorder() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let bottom =
            wasm.game
                .create_hidden_card_placeholder(alice, Zone::Library, 0, "slot-0".to_string());
        let top =
            wasm.game
                .create_hidden_card_placeholder(alice, Zone::Library, 1, "slot-1".to_string());

        let before = wasm.capture_crypto_audit_state();
        wasm.game.set_player_library_order_with_audit(
            alice,
            vec![top, bottom],
            "test nonrandom reorder",
        );
        wasm.update_crypto_requirements_from(before);

        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "hidden_order_update"
                && requirement.owner == alice.index() as u8
                && requirement.zone == "library"
                && requirement.before_order == Some(vec![bottom.0, top.0])
                && requirement.after_order == Some(vec![top.0, bottom.0])
        }));
        assert!(!wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "verifiable_shuffle"
                && requirement.owner == alice.index() as u8
        }));
    }

    #[test]
    fn crypto_requirements_for_search_shuffle_exclude_card_put_on_top() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let card_a =
            wasm.game
                .create_hidden_card_placeholder(alice, Zone::Library, 0, "slot-0".to_string());
        let card_b =
            wasm.game
                .create_hidden_card_placeholder(alice, Zone::Library, 1, "slot-1".to_string());
        let card_c =
            wasm.game
                .create_hidden_card_placeholder(alice, Zone::Library, 2, "slot-2".to_string());
        let tutored =
            wasm.game
                .create_hidden_card_placeholder(alice, Zone::Library, 3, "slot-3".to_string());

        let before = wasm.capture_crypto_audit_state();
        assert!(wasm.game.shuffle_library_except_then_put_on_top(
            alice,
            &[tutored],
            "searched card put on top after library shuffle",
        ));
        wasm.update_crypto_requirements_from(before);

        let shuffle = wasm
            .last_crypto_requirements
            .iter()
            .find(|requirement| requirement.requirement_type == "verifiable_shuffle")
            .expect("search shuffle should require ziffle proof");
        assert_eq!(shuffle.count, Some(3));
        assert_eq!(
            shuffle.before_order.as_ref().map(Vec::len),
            Some(3),
            "the searched card is not part of the randomized library subset"
        );
        assert_eq!(shuffle.after_order.as_ref().map(Vec::len), Some(3));
        let before_ids = shuffle.before_order.as_ref().expect("before order");
        assert!(before_ids.contains(&card_a.0));
        assert!(before_ids.contains(&card_b.0));
        assert!(before_ids.contains(&card_c.0));
        assert!(!before_ids.contains(&tutored.0));
        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "hidden_order_update"
                && requirement
                    .before_order
                    .as_ref()
                    .is_some_and(|order| order.len() == 4)
                && requirement
                    .after_order
                    .as_ref()
                    .is_some_and(|order| order.len() == 4)
        }));
    }

    #[test]
    fn crypto_requirements_for_search_shuffle_support_card_third_from_top() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let _card_a =
            wasm.game
                .create_hidden_card_placeholder(alice, Zone::Library, 0, "slot-0".to_string());
        let _card_b =
            wasm.game
                .create_hidden_card_placeholder(alice, Zone::Library, 1, "slot-1".to_string());
        let _card_c =
            wasm.game
                .create_hidden_card_placeholder(alice, Zone::Library, 2, "slot-2".to_string());
        let tutored =
            wasm.game
                .create_hidden_card_placeholder(alice, Zone::Library, 3, "slot-3".to_string());

        let before = wasm.capture_crypto_audit_state();
        assert!(wasm.game.shuffle_library_except_then_insert_from_top(
            alice,
            &[tutored],
            3,
            "searched card put third from top after library shuffle",
        ));
        wasm.update_crypto_requirements_from(before);

        let shuffle = wasm
            .last_crypto_requirements
            .iter()
            .find(|requirement| requirement.requirement_type == "verifiable_shuffle")
            .expect("search shuffle should require ziffle proof");
        assert_eq!(shuffle.count, Some(3));
        assert!(
            !shuffle
                .before_order
                .as_ref()
                .expect("before order")
                .contains(&tutored.0)
        );

        let order_update = wasm
            .last_crypto_requirements
            .iter()
            .find(|requirement| requirement.requirement_type == "hidden_order_update")
            .expect("searched-card placement should require commitment remapping");
        let after_order = order_update.after_order.as_ref().expect("after order");
        assert_eq!(after_order[after_order.len() - 3], tutored.0);
    }

    #[test]
    fn public_view_requirements_stay_scoped_to_each_revealing_player() {
        let mut wasm = WasmGame::new();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let alice_top = wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Library,
            3,
            "alice-parley-top".to_string(),
        );
        let bob_top = wasm.game.create_hidden_card_placeholder(
            bob,
            Zone::Library,
            9,
            "bob-parley-top".to_string(),
        );
        let source = ObjectId::from_raw(77);
        let description = "Parley reveal".to_string();
        let alice_view = ironsmith::decisions::context::ViewCardsContext::new(
            alice,
            alice,
            Some(source),
            Zone::Library,
            description.clone(),
        )
        .with_public(true);
        let bob_view = ironsmith::decisions::context::ViewCardsContext::new(
            alice,
            bob,
            Some(source),
            Zone::Library,
            description,
        )
        .with_public(true);

        merge_active_viewed_cards(
            &wasm.game,
            &mut wasm.active_viewed_cards,
            alice,
            &[alice_top],
            &alice_view,
        );
        merge_active_viewed_cards(
            &wasm.game,
            &mut wasm.active_viewed_cards,
            alice,
            &[bob_top],
            &bob_view,
        );
        merge_audit_viewed_cards(
            &wasm.game,
            &mut wasm.active_audit_viewed_cards,
            alice,
            &[alice_top],
            &alice_view,
        );
        merge_audit_viewed_cards(
            &wasm.game,
            &mut wasm.active_audit_viewed_cards,
            alice,
            &[bob_top],
            &bob_view,
        );

        assert_eq!(
            wasm.active_viewed_cards
                .as_ref()
                .map(|view| view.cards.len()),
            Some(2),
            "the UI should still get one combined revealed-card strip"
        );
        assert_eq!(
            wasm.active_audit_viewed_cards.len(),
            2,
            "audit view windows must stay owner-scoped"
        );

        let before = wasm.capture_crypto_audit_state();
        wasm.update_crypto_requirements_from(before);

        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "public_view_window"
                && requirement.owner == alice.index() as u8
                && requirement.zone == "library"
                && requirement.count == Some(1)
        }));
        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "public_view_window"
                && requirement.owner == bob.index() as u8
                && requirement.zone == "library"
                && requirement.count == Some(1)
        }));
        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "public_open"
                && requirement.owner == alice.index() as u8
                && requirement.object_id == Some(alice_top.0)
                && requirement.commitment.as_deref() == Some("alice-parley-top")
        }));
        assert!(wasm.last_crypto_requirements.iter().any(|requirement| {
            requirement.requirement_type == "public_open"
                && requirement.owner == bob.index() as u8
                && requirement.object_id == Some(bob_top.0)
                && requirement.commitment.as_deref() == Some("bob-parley-top")
        }));
    }
}


#[cfg(all(test, target_arch = "wasm32"))]
mod tests;
#[cfg(test)]
#[path="tests/copy_source_replay.rs"]
mod copy_source_replay_tests;

#[cfg(test)]
#[path = "tests/blazing_shoal.rs"]
mod blazing_shoal_tests;

#[cfg(test)]
#[path = "tests/port_payment_probe.rs"]
mod port_payment_probe_tests;

#[cfg(test)]
#[path = "tests/sunborn_probe.rs"]
mod sunborn_probe_tests;

#[cfg(test)]
#[path = "tests/viewed_card_acknowledgement.rs"]
mod viewed_card_acknowledgement_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/territorial_kavu.rs"]
mod territorial_kavu_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/cumulative_action_costs.rs"]
mod cumulative_action_cost_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/opposition_agent_search.rs"]
mod opposition_agent_search_tests;

#[derive(Debug, Clone, Serialize)]
struct ManualManaAbilityView {
    source_id: String,
    ability_index: usize,
    source_name: String,
    label: String,
}

fn manual_mana_ability_views(
    game: &GameState,
    request: &ironsmith::mana_payment::ManaPaymentRequest,
) -> Result<Vec<ManualManaAbilityView>, ironsmith::effects::ExecutionError> {
    let counters = snapshot_id_counters();
    let inventory = ironsmith::mana_payment::manual_mana_abilities_checked(game, request);
    restore_id_counters(counters);
    inventory.map(|inventory| manual_mana_views_from_inventory(game, inventory))
}

fn immediate_manual_mana_ability_views(
    game: &GameState,
    request: &ironsmith::mana_payment::ManaPaymentRequest,
) -> Result<Vec<ManualManaAbilityView>, ironsmith::effects::ExecutionError> {
    let counters = snapshot_id_counters();
    let inventory = ironsmith::mana_payment::immediate_manual_mana_abilities_checked(game, request);
    restore_id_counters(counters);
    inventory.map(|inventory| manual_mana_views_from_inventory(game, inventory))
}

fn manual_mana_views_from_inventory(
    game: &GameState,
    inventory: Vec<(ObjectId, usize)>,
) -> Vec<ManualManaAbilityView> {
    inventory.into_iter()
        .filter_map(|(source, ability_index)| {
            let object = game.object(source)?;
            Some(ManualManaAbilityView {
                source_id: source.0.to_string(),
                ability_index,
                source_name: object.name.to_string(),
                label: current_ability_action_text(game, source, ability_index)
                    .unwrap_or_else(|| "Activate mana ability".to_string()),
            })
        })
        .collect()
}

fn mana_payment_options_view(
    game: &GameState,
    request: &mut ironsmith::mana_payment::ManaPaymentRequest,
) -> Result<ManaPaymentOptionsView, ironsmith::effects::ExecutionError> {
    let counters = snapshot_id_counters();
    let inventory = ironsmith::mana_payment::mana_payment_ready_and_manual_inventory_checked(
        game, request, || WasmReplayDecisionMaker::new(&[]));
    restore_id_counters(counters);
    let (ready, manual) = inventory?;
    let mana_abilities = manual_mana_views_from_inventory(game, manual);
    request.preferences = Default::default();
    let activation_options = mana_activation_views_from_inventory(game, request, &ready);
    Ok(ManaPaymentOptionsView { activation_options, mana_abilities })
}

#[cfg(test)]
mod shared_payment_inventory_tests {
    use super::*;

    #[test]
    fn colorless_payment_selection_round_trips_distinct_from_an_open_menu() {
        let names = mana_selection_names(&[]);
        assert_eq!(names, ["colorless"]);
        for (selection, expected) in [(None, None), (Some(vec![]), None), (Some(names), Some(vec![]))] {
            let command = ManaPaymentActivationCommand {
                source_id: "1".into(), ability_index: 0, color_restriction: selection,
            };
            assert_eq!(command.into_runtime().unwrap().color_restriction, expected);
        }
    }

    #[test]
    fn combined_payment_views_preserve_prompt_only_and_manual_choices() {
        let _ids = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into()], 20);
        let alice = PlayerId::from_index(0);
        for choice in [false, true] {
            let effect = if choice {
                ironsmith::effect::Effect::add_mana_of_any_color_restricted(1,
                    vec![ironsmith::color::Color::Green, ironsmith::color::Color::Blue])
            } else { ironsmith::effect::Effect::add_mana(vec![ironsmith::ManaSymbol::Green]) };
            let definition = ironsmith::cards::builders::CardDefinitionBuilder::new(ironsmith::ids::CardId::new(), "Inventory source")
                .card_types(vec![ironsmith::types::CardType::Land])
                .with_ability(ironsmith::Ability::mana_with_effects(
                    ironsmith::cost::TotalCost::free(),
                    vec![effect, ironsmith::effect::Effect::gain_life(1)])).build();
            let source = game.create_object_from_definition(&definition, alice, ironsmith::Zone::Battlefield);
            assert!(!game.object(source).unwrap().abilities_vec().is_empty());
            let mut staged = game.clone();
            ironsmith::special_actions::perform_activate_mana_ability(&mut staged, alice, source, 0,
                &mut ironsmith::decision::SelectFirstDecisionMaker).expect("fixture mana source must activate");
            assert!(staged.player(alice).unwrap().mana_pool.total() > 0);
        }
        game.refresh_continuous_state().unwrap();
        let cost = ironsmith::mana::ManaCost::from_pips(vec![vec![ironsmith::ManaSymbol::Green]]);
        let spell = ironsmith::cards::builders::CardDefinitionBuilder::new(ironsmith::ids::CardId::new(), "Inventory spell")
            .card_types(vec![ironsmith::types::CardType::Sorcery]).mana_cost(cost.clone()).build();
        let spell_id = game.create_object_from_definition(&spell, alice, ironsmith::Zone::Hand);
        let mut request = ironsmith::mana_payment::ManaPaymentRequest::new(alice, spell_id,
            ironsmith::costs::PaymentReason::CastSpell, cost);
        let manual = manual_mana_ability_views(&game, &request).unwrap();
        let ready = mana_activation_option_views(&game, &request).unwrap();
        let combined = mana_payment_options_view(&game, &mut request).unwrap();
        assert_eq!(serde_json::to_value(&combined.mana_abilities).unwrap(), serde_json::to_value(&manual).unwrap());
        assert_eq!(serde_json::to_value(&combined.activation_options).unwrap(), serde_json::to_value(&ready).unwrap());
        assert!(!combined.mana_abilities.is_empty(), "ready={:?}, manual={:?}", serde_json::to_value(&ready), serde_json::to_value(&manual));
        assert!(!combined.activation_options.is_empty());
        assert_eq!(game.player(alice).unwrap().life, 20);
        assert_eq!(game.player(alice).unwrap().mana_pool.total(), 0);
        assert!(game.battlefield.iter().all(|id| !game.is_tapped(*id)));
    }
}

#[cfg(test)]
mod revealed_hand_crypto_scope_tests {
    use super::*;
    use ironsmith::ability::Ability;
    use ironsmith::cards::builders::CardDefinitionBuilder;
    use ironsmith::static_abilities::StaticAbility;
    #[test]
    fn self_and_global_revelation_require_public_hand_openings_through_source_transitions() {
        let _ids = crate::test_id_counter_guard();
        for global in [false, true] {
            let mut wasm = WasmGame::new();
            wasm.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 1);
            let alice = PlayerId::from_index(0); let bob = PlayerId::from_index(1);
            let first = wasm.game.create_hidden_card_placeholder(alice, Zone::Hand, 3, "alice-hand-scope-proof".into());
            let second = wasm.game.create_hidden_card_placeholder(bob, Zone::Hand, 4, "bob-hand-scope-proof".into());
            let library = wasm.game.create_hidden_card_placeholder(alice, Zone::Library, 5, "library-must-stay-private".into());
            let source = CardDefinitionBuilder::new(CardId::new(), "Revealed hand opening probe")
                .card_types(vec![CardType::Enchantment]).with_ability(Ability::static_ability(if global {
                    StaticAbility::players_play_with_hands_revealed()
                } else { StaticAbility::controller_plays_with_hand_revealed() })).build();
            let before = wasm.capture_crypto_audit_state();
            let host = wasm.game.create_object_from_definition(&source, alice, Zone::Battlefield);
            wasm.update_crypto_requirements_from(before);
            let verify = |wasm: &WasmGame, controller: PlayerId, active: bool| {
                for (player, id, commitment) in [(alice, first, "alice-hand-scope-proof"), (bob, second, "bob-hand-scope-proof")] {
                    let expected = active && (global || player == controller);
                    assert_eq!(wasm.last_crypto_requirements.iter().any(|requirement|
                        requirement.requirement_type == "public_view_window" && requirement.owner == player.index() as u8
                            && requirement.zone == "hand" && requirement.count == Some(1)), expected);
                    assert_eq!(wasm.last_crypto_requirements.iter().any(|requirement|
                        requirement.requirement_type == "public_open" && requirement.owner == player.index() as u8
                            && requirement.object_id == Some(id.0) && requirement.commitment.as_deref() == Some(commitment)
                            && requirement.visibility.as_deref() == Some("public")), expected);
                }
                assert!(!wasm.last_crypto_requirements.iter().any(|requirement|
                    requirement.requirement_type == "public_open" && requirement.object_id == Some(library.0)));
            };
            verify(&wasm, alice, true);
            // A proof may reopen a card whose identity is already known locally.
            // Hydration must keep its physical binding and current object state.
            let known = CardDefinitionBuilder::new(CardId::new(), "Known hand identity").card_types(vec![CardType::Artifact]).build();
            wasm.registry.register(known.clone());
            wasm.game.reveal_hidden_card_with_definition(first, &known).unwrap();
            wasm.game.object_mut(first).unwrap().add_counters(ironsmith::object::CounterType::Charge, 2);
            let stable = wasm.game.object(first).unwrap().stable_id;
            wasm.game.reveal_hidden_card_with_definition(first, &known).unwrap();
            assert_eq!(wasm.game.object(first).unwrap().stable_id, stable);
            assert_eq!(wasm.game.object(first).unwrap().counters.get(&ironsmith::object::CounterType::Charge), Some(&2));
            assert_eq!(wasm.game.hidden_card_info(first).unwrap().commitment, "alice-hand-scope-proof");
            let before = wasm.capture_crypto_audit_state(); wasm.game.set_current_controller(host, bob).unwrap();
            wasm.update_crypto_requirements_from(before); verify(&wasm, bob, true);
            let before = wasm.capture_crypto_audit_state(); wasm.game.phase_out(host);
            wasm.update_crypto_requirements_from(before); verify(&wasm, bob, false);
            let before = wasm.capture_crypto_audit_state(); wasm.game.phase_in(host);
            wasm.update_crypto_requirements_from(before); verify(&wasm, bob, true);
            let before = wasm.capture_crypto_audit_state(); wasm.game.move_object_by_effect(host, Zone::Graveyard).unwrap();
            wasm.update_crypto_requirements_from(before); verify(&wasm, bob, false);
        }
    }
}

#[cfg(test)]
fn resource_payment_test_fixture() -> (GameState, PlayerId, ObjectId, ironsmith::mana_payment::ManaPaymentRequest) {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let player = PlayerId::from_index(0);
    game.turn.active_player = player; game.turn.priority_player = Some(player);
    game.turn.phase = ironsmith::game_state::Phase::FirstMain; game.turn.step = None;
    let card = ironsmith::CardBuilder::new(ironsmith::CardId::new(), "Resource UI source")
        .card_types(vec![ironsmith::CardType::Land]).build();
    let source = game.create_object_from_card(&card, player, Zone::Battlefield);
    game.object_mut(source).unwrap().abilities_mut().push(ironsmith::Ability::mana(
        ironsmith::cost::TotalCost::from_cost(ironsmith::costs::Cost::tap()), vec![ManaSymbol::Green]));
    game.effect_store.replacement_effects.add_resolution_effect(ironsmith::replacement::ReplacementEffect::with_matcher(
        source, player, ironsmith::events::mana::matchers::ManaProducedBySourceMatcher::new(ironsmith::target::ObjectFilter::specific(source)),
        ironsmith::replacement::ReplacementAction::Additionally(vec![ironsmith::effect::Effect::new(ironsmith::effects::CreateTokenEffect::you(ironsmith::cards::tokens::treasure_token_definition(), 2))]),
    ));
    let request = ironsmith::mana_payment::ManaPaymentRequest::new(player, source,
        ironsmith::costs::PaymentReason::Effect, ironsmith::mana::ManaCost::from_symbols(vec![ManaSymbol::Green]));
    (game, player, source, request)
}


#[cfg(test)]
mod independent_price_action_reference_tests {
    use super::*;
    #[test]
    fn public_price_reference_distinguishes_origins_and_price_choices_without_native_occurrence_ids() {
        use ironsmith::alternative_cast::{CastingMethod, GrantSelection};
        use ironsmith::grant_registry::GrantPermissionIdentity;
        let method = CastingMethod::AlternativePrice {
            origin: Box::new(CastingMethod::PlayFrom {source:ObjectId::from_raw(11),zone:Zone::Exile,use_alternative:None}),
            origin_permission: Some(GrantSelection {identity:GrantPermissionIdentity::Stored(71),source:ObjectId::from_raw(11),index:0}),
            price: GrantSelection {identity:GrantPermissionIdentity::Stored(73),source:ObjectId::from_raw(12),index:1},
            prototype: None,
        };
        let reference=wasm_game_impl::casting_method_ref(&method);
        let json=serde_json::to_value(&reference).unwrap();
        assert_eq!(json["kind"],"alternative_price");
        assert_eq!(json["price"],serde_json::json!({"source":12,"index":1}));
        assert_eq!(serde_json::from_value::<CastingMethodRef>(json).unwrap(),reference);
        let mut different=method.clone();
        if let CastingMethod::AlternativePrice{price,..}=&mut different {price.index=2;price.identity=GrantPermissionIdentity::Stored(75);}
        assert_ne!(wasm_game_impl::casting_method_ref(&different),reference);
        let mut prototyped=method.clone();
        if let CastingMethod::AlternativePrice{prototype,..}=&mut prototyped { *prototype=Some(0); }
        let prototype_ref=wasm_game_impl::casting_method_ref(&prototyped);
        assert_ne!(prototype_ref,reference);
        assert_eq!(serde_json::to_value(prototype_ref).unwrap()["prototype"],0);
        let old=CastingMethodRef::PlayFrom{source:11,zone:"exile".into(),use_alternative:None};
        assert_eq!(serde_json::to_value(old).unwrap(),serde_json::json!({"kind":"play_from","source":11,"zone":"exile","use_alternative":null}));
    }
}

#[cfg(test)]
mod exact_permission_action_reference_tests {
    use super::*;
    use ironsmith::alternative_cast::{CastingMethod, GrantSelection};
    use ironsmith::grant_registry::GrantPermissionIdentity;

    #[test]
    fn unmarked_play_from_variants_keep_their_old_json_bytes() {
        let source = ObjectId::from_raw(11);
        for (method, expected) in [
            (CastingMethod::PlayFrom { source, zone: Zone::Exile, use_alternative: None },
                r#"{"kind":"play_from","source":11,"zone":"exile","use_alternative":null}"#),
            (CastingMethod::SplitOtherHalfPlayFrom { source, zone: Zone::Exile, use_alternative: None },
                r#"{"kind":"split_other_half_play_from","source":11,"zone":"exile","use_alternative":null}"#),
            (CastingMethod::FaceDownPlayFrom { source, zone: Zone::Library },
                r#"{"kind":"face_down_play_from","source":11,"zone":"library"}"#),
        ] {
            let reference = wasm_game_impl::casting_method_ref(&method);
            assert_eq!(serde_json::to_string(&reference).unwrap(), expected);
            assert_eq!(serde_json::from_str::<CastingMethodRef>(expected).unwrap(), reference);
        }
    }

    #[test]
    fn exact_refs_distinguish_same_source_choices_without_exposing_native_identity() {
        let source = ObjectId::from_raw(11);
        let first = CastingMethod::ExactPermission {
            origin: Box::new(CastingMethod::PlayFrom { source, zone: Zone::Exile, use_alternative: None }),
            permission: GrantSelection { identity: GrantPermissionIdentity::Stored(71), source, index: 0 },
        };
        let reference = wasm_game_impl::casting_method_ref(&first);
        let json = serde_json::to_value(&reference).unwrap();
        assert_eq!(json, serde_json::json!({
            "kind": "exact_permission",
            "origin": { "kind": "play_from", "source": 11, "zone": "exile", "use_alternative": null },
            "permission": { "source": 11, "index": 0 },
        }));
        assert_eq!(serde_json::from_value::<CastingMethodRef>(json).unwrap(), reference);
        let mut second = first.clone();
        if let CastingMethod::ExactPermission { permission, .. } = &mut second {
            permission.index = 1;
            permission.identity = GrantPermissionIdentity::Stored(72);
        }
        assert_ne!(wasm_game_impl::casting_method_ref(&second), reference);
        // The selector addresses the signed menu/state, not an occurrence
        // across unrelated states. Native identity is checked by admission.
        if let CastingMethod::ExactPermission { permission, .. } = &mut second {
            permission.index = 0;
        }
        assert_ne!(second, first);
        assert_eq!(wasm_game_impl::casting_method_ref(&second), reference);
    }
}

#[cfg(test)]
mod combined_object_choice_view_tests {
    use super::*;
    use ironsmith::decisions::context::{ObjectSelectionAlternative, SelectObjectsContext, SelectableObject};

    #[test]
    fn combined_object_choice_view_uses_candidate_indices_for_hidden_identities() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let first = game.create_hidden_card_placeholder(alice, Zone::Hand, 0, "first".into());
        let second = game.create_hidden_card_placeholder(alice, Zone::Hand, 1, "second".into());
        let mut objects = SelectObjectsContext::new(alice, None, "Discard one or two cards",
            vec![SelectableObject::new(first, "Hidden Card"), SelectableObject::new(second, "Hidden Card")], 1, Some(2));
        objects.alternatives = vec![
            ObjectSelectionAlternative { description: "One qualifying card".into(), candidates: vec![second], min: 1, max: 1 },
            ObjectSelectionAlternative { description: "Two cards".into(), candidates: vec![first, second], min: 2, max: 2 },
        ];
        assert!(!objects.selection_satisfies_alternatives(&[first]));
        assert!(objects.selection_satisfies_alternatives(&[second]));
        assert!(objects.selection_satisfies_alternatives(&[first, second]));
        let decision = DecisionContext::SelectObjects(objects);
        let snapshot = GameSnapshot::from_game(&game, alice, Some(&decision), None, None, None, None,
            Vec::new(), None, false, None, 0);
        let DecisionView::SelectObjects { selection_alternatives, candidates, .. } = snapshot.decision.unwrap() else { panic!("expected object selection") };
        assert_eq!(selection_alternatives[0].candidate_indices, vec![1]);
        assert_eq!(selection_alternatives[1].candidate_indices, vec![0, 1]);
        assert!(candidates.iter().all(|candidate| candidate.name.eq_ignore_ascii_case("hidden card")));
        assert_eq!(selection_alternatives[0].min, 1);
        assert_eq!(selection_alternatives[1].min, 2);
        let opponent = DecisionView::from_context(&game, &decision, bob, None, None);
        let DecisionView::SelectObjects { selection_alternatives, .. } = opponent else { panic!("expected object selection") };
        assert!(selection_alternatives.is_empty(), "eligibility must not reveal hidden card types to opponents");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/choice_steps.rs"]
mod choice_step_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/highway_robbery.rs"]
mod highway_robbery_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/library_knowledge.rs"]
mod library_knowledge_tests;
