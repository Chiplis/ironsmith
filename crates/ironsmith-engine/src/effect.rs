//! Effect system for spells and abilities.
//!
//! Effects are one-shot game actions that occur when a spell or ability resolves.
//! This module defines the vocabulary of effects that can be composed into abilities.
//!
//! ## Effect Results and Outcomes
//!
//! Effects return an `EffectOutcome` when executed, which contains:
//! - An `OutcomeStatus` control-flow status
//! - An `OutcomeValue` structured payload
//! - A `Vec<TriggerEvent>` of game events that occurred during execution
//! - A `Vec<ExecutionFact>` of non-triggerable execution metadata
//!
//! `OutcomeStatus` carries control flow (`Succeeded`, `Declined`, `TargetInvalid`,
//! `Prevented`, `Protected`, `Impossible`, `Replaced`), while `OutcomeValue`
//! carries structured payloads like counts, object IDs, mana added, or
//! monstrosity application.
//!
//! Effects can be labeled with `EffectId` using `Effect::with_id`, and later effects
//! can reference those results using `Effect::if_` with an `EffectPredicate`.

#[cfg(test)]
use crate::color::ColorSet;
use crate::effects::{EffectExecutionCategory, EffectExecutor};
use crate::filter::{ObjectFilterExt as _, PlayerFilterExt as _};
use crate::game_state::GameState;
#[cfg(test)]
use crate::ids::StableId;
use crate::ids::{ObjectId, PlayerId};
use crate::mana::ManaSymbol;
use crate::object::CounterType;
pub use crate::snapshot::ObjectSnapshot;
use crate::tag::TagKey;
use crate::target::{ChooseSpec, ObjectFilter, ObjectRef, PlayerFilter};
#[cfg(test)]
use crate::types::CardType;
use crate::zone::Zone;
pub use ironsmith_core::effect::{
    ChoiceAggregateConstraint, ChoiceAggregateMetric, ChoiceCount, EffectId,
    RestrictionDurationSurface, RestrictionStart, SearchSelectionMode,
};
pub use ironsmith_core::{
    Comparison, ConditionalModeRange, EffectPredicate, EventValueSpec, PriorEffectResultActor,
    PriorEffectResultQuantifier, PriorEffectResultSurface, Until, ValueComparisonOperator,
};
use std::sync::Arc;

// ============================================================================
// Effect Identity and Results
// ============================================================================

/// Control-flow status of an effect execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum OutcomeStatus {
    /// Effect executed successfully.
    #[default]
    Succeeded,
    /// Player declined a "you may" choice.
    Declined,
    /// Target was invalid (doesn't exist, wrong zone, wrong characteristics).
    TargetInvalid,
    /// Effect was actively prevented (e.g., damage prevention shield).
    Prevented,
    /// Target was protected (indestructible, hexproof, "can't be countered", etc.).
    Protected,
    /// Effect was impossible to perform (empty library, no sacrifice targets, etc.).
    Impossible,
    /// Effect was replaced by another effect.
    Replaced,
}

impl OutcomeStatus {
    pub fn is_success(self) -> bool {
        !matches!(
            self,
            Self::Declined
                | Self::TargetInvalid
                | Self::Prevented
                | Self::Protected
                | Self::Impossible
        )
    }

    pub fn is_failure(self) -> bool {
        !self.is_success()
    }
}

/// Structured payload emitted by an effect execution.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum OutcomeValue {
    #[default]
    None,
    Count(i64),
    ManaAdded(Vec<ManaSymbol>),
    Objects(Vec<ObjectId>),
    MonstrosityApplied {
        creature: ObjectId,
        n: u32,
    },
}

impl OutcomeValue {
    pub fn as_count(&self) -> Option<i64> {
        match self {
            Self::Count(n) => Some(*n),
            Self::ManaAdded(mana) => Some(mana.len() as i64),
            _ => None,
        }
    }

    pub fn count_or_zero(&self) -> i64 {
        self.as_count().unwrap_or(0)
    }

    pub fn objects(&self) -> Option<&[ObjectId]> {
        match self {
            Self::Objects(ids) => Some(ids.as_slice()),
            _ => None,
        }
    }

    pub fn mana_added(&self) -> Option<&[ManaSymbol]> {
        match self {
            Self::ManaAdded(mana) => Some(mana.as_slice()),
            _ => None,
        }
    }

    pub fn something_happened(&self) -> bool {
        match self {
            Self::None => false,
            Self::Count(n) => *n > 0,
            Self::ManaAdded(mana) => !mana.is_empty(),
            Self::Objects(objs) => !objs.is_empty(),
            Self::MonstrosityApplied { .. } => true,
        }
    }
}

// ============================================================================
// Effect Outcome (result + events)
// ============================================================================

/// Compatibility name for complete immutable original-result evidence.
pub type OutcomeObjectMemory = ObjectSnapshot;

/// Original recipient evidence for one damage instruction, before damage's
/// life/counter consequences and independently of any redirection destination.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum DamageRecipientBefore {
    Player {
        player: PlayerId,
        life: i32,
    },
    Object {
        object: ObjectId,
        was_creature: bool,
        loyalty: Option<u32>,
    },
}

/// A retained flip from one exact instruction, independent of event draining.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct CoinFlipResult {
    pub player: PlayerId,
    pub face: ironsmith_core::CoinFace,
    pub call: Option<ironsmith_core::CoinFace>,
    pub winner: Option<PlayerId>,
    pub loser: Option<PlayerId>,
    pub turn_ordinal: u32,
    pub instruction_ordinal: u32,
    /// Opponent paired with this original retained coin, independent of who flips it.
    pub associated_player: Option<PlayerId>,
}

/// An authored destination and the entry owner's actual attachment verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize, serde::Deserialize))]
pub struct EntryAttachmentChoice {
    pub target: Option<crate::object::AttachmentTarget>,
    pub performed: bool,
}

/// Exact before/after incarnations, never reconstructed from attachment state.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize, serde::Deserialize))]
pub struct EntryAttachmentReceipt {
    pub original_object: ObjectId,
    pub entered_object: ObjectId,
    pub choice: EntryAttachmentChoice,
    pub provenance: crate::provenance::ProvNodeId,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize, serde::Deserialize))]
pub enum ExecutionFact {
    Accepted,
    Declined,
    TargetInvalid,
    Prevented,
    Protected,
    Impossible,
    Replaced,
    ChosenObjects(Vec<ObjectId>),
    /// Current object identities explicitly produced by the effect.
    ///
    /// Unlike affected-object memory, these IDs refer to the post-effect
    /// objects that downstream effects should act on.
    ResultObjects(Vec<ObjectId>),
    AffectedObjects(Vec<ObjectId>),
    /// Origin identities of creatures actually put into a graveyard from
    /// the battlefield, retained after event reporting consumes its receipts.
    ObjectsDied(Vec<ObjectId>),
    /// Complete action-time snapshots; an empty vector explicitly records an empty set.
    ActionObjects {
        action: PriorEffectAction,
        player: Option<PlayerId>,
        objects: Vec<ObjectSnapshot>,
    },
    /// Frozen destination objects explicitly exported by this instruction.
    ResultObjectMemory(Vec<ObjectSnapshot>),
    ChosenObjectMemory(Vec<ObjectSnapshot>),
    AffectedObjectMemory(Vec<ObjectSnapshot>),
    PlayerAffectedObjectMemory(Vec<(PlayerId, Vec<ObjectSnapshot>)>),
    PlayerCounts(Vec<(PlayerId, i64)>),
    ExcessDamageDealt,
    ExcessDamage(u32),
    /// Actual prevention, retained independently of the trigger queue.
    PreventedDamageReceipt {
        receipt: crate::provenance::ProvNodeId,
        amount: u32,
    },
    ChosenOptions(Vec<usize>),
    ChosenNumber(u32),
    /// Quantity selected for the original instruction, before replacements.
    /// Compound quantity owners append their total after child receipts. This
    /// is independent of actual action metrics and auxiliary replacement work.
    RequestedAmount(u64),
    OtherNumber(u32),
    AppliedNameSticker {
        sticker_id: u64,
        name: String,
    },
    /// A mana payment completed successfully at the given X value. This is
    /// distinct from the numeric payload so a legal X=0 payment still counts
    /// as having happened.
    ManaPaid {
        x_value: u32,
    },
    CoinFlip {
        face: ironsmith_core::CoinFace,
        call: Option<ironsmith_core::CoinFace>,
        winner: Option<PlayerId>,
        loser: Option<PlayerId>,
    },
    /// Captured once for each distinct original damage recipient.
    DamageRecipientBefore(DamageRecipientBefore),
    /// Exact successful original arrivals, before replacement-added programs.
    /// This is not selection/reveal evidence and does not include draws.
    CardsPutIntoHand {
        player: PlayerId,
        cards: Vec<ObjectSnapshot>,
    },
    /// Exact completed original sacrifice action, before replacement programs.
    /// An empty receipt is a known prevented/substituted action, not missing
    /// evidence. Appended after deferred additions so nested sacrifices cannot
    /// supply the outer action's result.
    OriginalSacrificeObjects(Vec<OutcomeObjectMemory>),
    /// Retained results from one exact coin instruction; appended for wire stability.
    CoinFlips(Vec<CoinFlipResult>),
    /// Exact card arrivals from one original move instruction. Recorded before
    /// deferred replacement programs; each memory carries the actual zone.
    /// An empty vector is completed zero movement, not missing evidence.
    OriginalZoneMoveCards(Vec<OutcomeObjectMemory>),
    /// One completed local color decision, including when its source left.
    ChosenColor(crate::color::Color),
    /// Exact cards disclosed by this reveal instruction. Empty is a completed
    /// empty reveal; absence is unavailable evidence.
    RevealedCards(Vec<OutcomeObjectMemory>),
    /// Source snapshot, authored destination, and exact original arrival for
    /// every moved object. Includes tokens and excludes replacement additions.
    OriginalZoneMoveObjects(Vec<(OutcomeObjectMemory, crate::zone::Zone, OutcomeObjectMemory)>),
    /// Exact pre-movement observers for completed original subjects. This
    /// packet is retained even when the physical event is queued separately
    /// rather than returned in an instruction's outcome event list.
    OriginalZoneMoveObservers { objects: Vec<ObjectId>, sources: Vec<OutcomeObjectMemory> },
    /// Exact authored entry attachment results; empty explicitly means none.
    EntryAttachments(Vec<EntryAttachmentReceipt>),
    /// Eligibility of the original choice, captured before its selected action.
    ChoiceAvailability { available: bool },
    /// The library contained fewer cards than a mandatory mill required.
    /// Retain the partial result for "cards milled this way" independently.
    IncompleteMill,
    /// A reflexive "Draw N cards. When you do ..." observes completed draws
    /// by this player, including replacement draws, independently of LKI.
    DrawInstructionCompleted(bool),
    /// Complete groups actually placed by one fixed-count instruction.
    CounterPlacementGroups(u32),
    /// Matching token identities after replacing a singular creation.
    SingularTokenCreations(Vec<crate::ids::ObjectId>),
    /// Choosing zero satisfies an "any number" offer but causes no discard
    /// event for a reflexive "when you do" ability.
    EmptyOptionalDiscard,
}

impl ExecutionFact {
    fn from_status(status: OutcomeStatus) -> Vec<Self> {
        match status {
            OutcomeStatus::Declined => vec![Self::Declined],
            OutcomeStatus::TargetInvalid => vec![Self::TargetInvalid],
            OutcomeStatus::Prevented => vec![Self::Prevented],
            OutcomeStatus::Protected => vec![Self::Protected],
            OutcomeStatus::Impossible => vec![Self::Impossible],
            OutcomeStatus::Replaced => vec![Self::Replaced],
            _ => Vec::new(),
        }
    }
}

/// The outcome of executing an effect, including emitted game events and
/// non-triggerable execution facts.
///
/// This type combines an explicit status/value pair with a list of `TriggerEvent`s that occurred
/// during execution. This enables centralized trigger checking in the game loop -
/// instead of effects directly firing triggers, they return events that the game
/// loop can process.
///
/// # Example
///
/// ```ignore
/// // Simple effect with no events
/// Ok(EffectOutcome::resolved())
///
/// // Effect that generated an event
/// Ok(EffectOutcome::count(3).with_event(TriggerEvent::new_with_provenance(DamageEvent { ... }, crate::provenance::ProvNodeId::default())))
///
/// // Aggregating multiple outcomes from child effects
/// let outcomes: Vec<EffectOutcome> = child_effects.iter()
///     .map(|e| execute_effect(game, e, ctx))
///     .collect::<Result<_, _>>()?;
/// Ok(EffectOutcome::aggregate(outcomes))
/// ```
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct EffectOutcome {
    /// Control-flow status of the effect execution.
    pub status: OutcomeStatus,
    /// Structured payload preserved for later consumers.
    pub value: OutcomeValue,
    /// Events that occurred during execution (for trigger checking). Not
    /// encoded: only event-free outcomes (hidden-claim filter contexts) are
    /// serialized.
    #[cfg_attr(feature = "serialization", serde(skip))]
    pub events: Vec<crate::triggers::TriggerEvent>,
    /// Non-triggerable execution metadata preserved across composition.
    pub execution_facts: Vec<ExecutionFact>,
    /// The authored instruction's result before auxiliary replacement payloads
    /// are merged for observation. Tags and object references use this boundary;
    /// the enclosing event stream and facts still retain all actual side effects.
    #[cfg_attr(
        feature = "serialization",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub instruction_result: Option<Box<EffectOutcome>>,
}

impl EffectOutcome {
    pub fn with_action_objects(
        self,
        action: PriorEffectAction,
        player: Option<PlayerId>,
        objects: Vec<ObjectSnapshot>,
    ) -> Self {
        self.with_execution_fact(ExecutionFact::ActionObjects {
            action,
            player,
            objects,
        })
    }

    pub fn coin_flip_results(&self) -> Option<&[CoinFlipResult]> {
        self.execution_facts
            .iter()
            .rev()
            .find_map(|fact| match fact {
                ExecutionFact::CoinFlips(results) => Some(results.as_slice()),
                _ => None,
            })
    }

    /// Keep the terminal authored summary and the complete chronological receipts.
    pub fn aggregate_terminal(outcomes: impl IntoIterator<Item = EffectOutcome>) -> Self {
        Self::aggregate_with_summary(outcomes, |results| {
            results
                .last()
                .cloned()
                .unwrap_or((OutcomeStatus::Succeeded, OutcomeValue::None))
        })
    }

    fn object_memory_from_ids(game: &GameState, objects: &[ObjectId]) -> Vec<ObjectSnapshot> {
        objects
            .iter()
            .filter_map(|id| ObjectSnapshot::from_object_id(game, *id))
            .collect()
    }

    fn is_meaningful(status: OutcomeStatus, value: &OutcomeValue) -> bool {
        status != OutcomeStatus::Succeeded || !matches!(value, OutcomeValue::None)
    }

    fn derive_summary(results: &[(OutcomeStatus, OutcomeValue)]) -> (OutcomeStatus, OutcomeValue) {
        let meaningful = results
            .iter()
            .filter(|(status, value)| Self::is_meaningful(*status, value))
            .cloned()
            .collect::<Vec<_>>();

        let Some((first_status, first_value)) = meaningful.first().cloned() else {
            return (OutcomeStatus::Succeeded, OutcomeValue::None);
        };
        if meaningful.len() == 1 {
            return (first_status, first_value);
        }
        if meaningful
            .iter()
            .all(|(status, value)| *status == first_status && *value == first_value)
        {
            return (first_status, first_value);
        }
        (OutcomeStatus::Succeeded, OutcomeValue::None)
    }

    fn derive_summary_summing_counts(
        results: &[(OutcomeStatus, OutcomeValue)],
    ) -> (OutcomeStatus, OutcomeValue) {
        let mut total_count = 0;
        let mut saw_count = false;
        let mut non_count_meaningful = Vec::new();

        for (status, value) in results {
            match (*status, value) {
                (OutcomeStatus::Succeeded, OutcomeValue::Count(n)) => {
                    saw_count = true;
                    total_count = n.saturating_add(total_count);
                }
                (OutcomeStatus::Succeeded, OutcomeValue::None) => {}
                // A canceled original event with an explicit zero quantity
                // does not make successful sibling counts unknowable. Its
                // payload events/facts are still retained by aggregation.
                (OutcomeStatus::Prevented | OutcomeStatus::Replaced, OutcomeValue::Count(0)) => {}
                other => non_count_meaningful.push((other.0, other.1.clone())),
            }
        }

        if saw_count && non_count_meaningful.is_empty() {
            return (OutcomeStatus::Succeeded, OutcomeValue::Count(total_count));
        }

        Self::derive_summary(results)
    }

    fn aggregate_with_summary(
        outcomes: impl IntoIterator<Item = EffectOutcome>,
        summary_fn: fn(&[(OutcomeStatus, OutcomeValue)]) -> (OutcomeStatus, OutcomeValue),
    ) -> Self {
        let outcomes = outcomes.into_iter().collect::<Vec<_>>();
        // Composition preserves every child's primary result, including plain
        // siblings. Auxiliary objects must not leak back into parent tags.
        let instruction_result = outcomes
            .iter()
            .any(|outcome| outcome.instruction_result.is_some())
            .then(|| {
                Box::new(Self::aggregate_with_summary(
                    outcomes
                        .iter()
                        .map(|outcome| outcome.instruction_result().clone())
                        .collect::<Vec<_>>(),
                    summary_fn,
                ))
            });
        let mut results = Vec::new();
        let mut all_events = Vec::new();
        let mut all_execution_facts = Vec::new();
        for outcome in outcomes {
            results.push((outcome.status, outcome.value));
            all_events.extend(outcome.events);
            all_execution_facts.extend(outcome.execution_facts);
        }
        let (status, value) = summary_fn(&results);
        let mut outcome = Self::with_details(
            status,
            value,
            all_events,
            Self::merge_execution_facts(all_execution_facts),
        );
        outcome.instruction_result = instruction_result;
        outcome
    }

    pub(crate) fn merge_execution_facts(facts: Vec<ExecutionFact>) -> Vec<ExecutionFact> {
        let mut other = Vec::new();
        let mut chosen_objects = Vec::new();
        let mut result_objects = Vec::new();
        let mut has_result_objects = false;
        let mut affected_objects = Vec::new();
        let mut result_memory = Vec::new();
        let mut chosen_memory = Vec::new();
        let mut affected_memory = Vec::new();
        let mut player_counts = Vec::new();
        let mut player_affected_memory = Vec::new();

        for fact in facts {
            match fact {
                ExecutionFact::ChosenObjects(ids) => chosen_objects.extend(ids),
                ExecutionFact::ResultObjects(ids) => {
                    has_result_objects = true;
                    result_objects.extend(ids);
                }
                ExecutionFact::AffectedObjects(ids) => affected_objects.extend(ids),
                ExecutionFact::ResultObjectMemory(memory) => result_memory.extend(memory),
                ExecutionFact::ChosenObjectMemory(memory) => chosen_memory.extend(memory),
                ExecutionFact::AffectedObjectMemory(memory) => affected_memory.extend(memory),
                ExecutionFact::PlayerCounts(counts) => player_counts.extend(counts),
                ExecutionFact::PlayerAffectedObjectMemory(partitions) => {
                    player_affected_memory.extend(partitions)
                }
                fact => other.push(fact),
            }
        }

        // Selection and result sets retain identity order. Observations from
        // different actions remain in ActionObjects; forwarding the same
        // selected/successor identity through wrappers does not multiply it.
        fn unique_ids(ids: &mut Vec<ObjectId>) {
            let mut seen = std::collections::HashSet::new();
            ids.retain(|id| seen.insert(*id));
        }
        fn unique_snapshots(snapshots: &mut Vec<ObjectSnapshot>) {
            let mut seen = std::collections::HashSet::new();
            snapshots.retain(|snapshot| seen.insert(snapshot.object_id));
        }
        unique_ids(&mut chosen_objects);
        unique_ids(&mut result_objects);
        unique_ids(&mut affected_objects);
        unique_snapshots(&mut chosen_memory);
        unique_snapshots(&mut result_memory);
        unique_snapshots(&mut affected_memory);

        if !chosen_objects.is_empty() {
            other.push(ExecutionFact::ChosenObjects(chosen_objects));
        }
        if has_result_objects {
            other.push(ExecutionFact::ResultObjects(result_objects));
        }
        if !affected_objects.is_empty() {
            other.push(ExecutionFact::AffectedObjects(affected_objects));
        }
        if !result_memory.is_empty() {
            other.push(ExecutionFact::ResultObjectMemory(result_memory));
        }
        if !chosen_memory.is_empty() {
            other.push(ExecutionFact::ChosenObjectMemory(chosen_memory));
        }
        if !affected_memory.is_empty() {
            other.push(ExecutionFact::AffectedObjectMemory(affected_memory));
        }
        if !player_counts.is_empty() {
            other.push(ExecutionFact::PlayerCounts(player_counts));
        }
        if !player_affected_memory.is_empty() {
            other.push(ExecutionFact::PlayerAffectedObjectMemory(
                player_affected_memory,
            ));
        }

        other
    }

    /// Create an outcome from just a status (no payload, no events).
    pub fn from_status(status: OutcomeStatus) -> Self {
        let value = OutcomeValue::None;
        Self {
            instruction_result: None,
            execution_facts: ExecutionFact::from_status(status),
            status,
            value,
            events: Vec::new(),
        }
    }

    /// Create an outcome from just a payload (successful, no events).
    pub fn from_value(value: OutcomeValue) -> Self {
        let status = OutcomeStatus::Succeeded;
        Self {
            instruction_result: None,
            execution_facts: Vec::new(),
            status,
            value,
            events: Vec::new(),
        }
    }

    /// Create an outcome with both status/value and events.
    pub fn new(
        status: OutcomeStatus,
        value: OutcomeValue,
        events: Vec<crate::triggers::TriggerEvent>,
    ) -> Self {
        Self {
            instruction_result: None,
            execution_facts: ExecutionFact::from_status(status),
            status,
            value,
            events,
        }
    }

    /// Create an outcome with status, payload, events, and explicit facts.
    pub fn with_details(
        status: OutcomeStatus,
        value: OutcomeValue,
        events: Vec<crate::triggers::TriggerEvent>,
        execution_facts: Vec<ExecutionFact>,
    ) -> Self {
        Self {
            instruction_result: None,
            status,
            value,
            events,
            execution_facts,
        }
    }

    /// Create a resolved outcome (no events).
    pub fn resolved() -> Self {
        Self::from_status(OutcomeStatus::Succeeded)
    }

    /// Create a count outcome (no events).
    pub fn count(n: impl Into<i64>) -> Self {
        Self::from_value(OutcomeValue::Count(n.into()))
    }

    pub fn mana_added(mana: Vec<ManaSymbol>) -> Self {
        Self::from_value(OutcomeValue::ManaAdded(mana))
    }

    pub fn with_objects(objects: Vec<ObjectId>) -> Self {
        Self::from_value(OutcomeValue::Objects(objects))
    }

    pub fn monstrosity_applied(creature: ObjectId, n: u32) -> Self {
        Self::from_value(OutcomeValue::MonstrosityApplied { creature, n })
    }

    pub fn declined() -> Self {
        Self::from_status(OutcomeStatus::Declined)
    }

    pub fn target_invalid() -> Self {
        Self::from_status(OutcomeStatus::TargetInvalid)
    }

    pub fn prevented() -> Self {
        Self::from_status(OutcomeStatus::Prevented)
    }

    pub fn protected() -> Self {
        Self::from_status(OutcomeStatus::Protected)
    }

    pub fn impossible() -> Self {
        Self::from_status(OutcomeStatus::Impossible)
    }

    pub fn replaced() -> Self {
        Self::from_status(OutcomeStatus::Replaced)
    }

    /// Add a single event to this outcome.
    pub fn with_event(mut self, event: crate::triggers::TriggerEvent) -> Self {
        self.events.push(event);
        self
    }

    /// Add multiple events to this outcome.
    pub fn with_events(
        mut self,
        events: impl IntoIterator<Item = crate::triggers::TriggerEvent>,
    ) -> Self {
        self.events.extend(events);
        self
    }

    /// Add a single execution fact to this outcome.
    pub fn with_execution_fact(mut self, fact: ExecutionFact) -> Self {
        self.record_instruction_fact(fact);
        self
    }

    /// Facts appended by the current instruction owner describe its result,
    /// including acceptance/terminal failure added by composition wrappers.
    /// Auxiliary observations enter through aggregate_replacement_outcomes.
    fn record_instruction_fact(&mut self, fact: ExecutionFact) {
        if let Some(original) = self.instruction_result.as_deref_mut() {
            original.record_instruction_fact(fact.clone());
        }
        self.execution_facts.push(fact);
    }

    /// Record this instruction's planned quantity independently of its result.
    pub(crate) fn with_requested_amount(self, amount: impl Into<u64>) -> Self {
        self.with_execution_fact(ExecutionFact::RequestedAmount(amount.into()))
    }

    /// The enclosing quantity owner's receipt overrides its component receipts.
    /// Replacement payloads never supply the original instruction's quantity.
    pub(crate) fn requested_amount(&self) -> Option<u64> {
        self.instruction_result()
            .execution_facts
            .iter()
            .rev()
            .find_map(|fact| match fact {
                ExecutionFact::RequestedAmount(amount) => Some(*amount),
                _ => None,
            })
    }

    /// Add multiple execution facts to this outcome.
    pub fn with_execution_facts(mut self, facts: impl IntoIterator<Item = ExecutionFact>) -> Self {
        for fact in facts {
            self.record_instruction_fact(fact);
        }
        self
    }

    /// Record object ids materially affected by the effect.
    pub fn with_affected_objects(self, objects: Vec<ObjectId>) -> Self {
        if objects.is_empty() {
            self
        } else {
            self.with_execution_fact(ExecutionFact::AffectedObjects(objects))
        }
    }

    /// Record current object identities explicitly produced by the effect.
    ///
    /// Use this when the compatibility payload must remain a count or another
    /// value, but follow-up effects need the post-effect object IDs.
    /// An empty vector is an authoritative empty result, not absent evidence.
    pub fn with_result_objects(self, objects: Vec<ObjectId>) -> Self {
        self.with_execution_fact(ExecutionFact::ResultObjects(objects))
    }

    /// Record affected object ids and their current object memory in one step.
    ///
    /// Effects that move objects out of their old zone should capture explicit
    /// `ObjectSnapshot` before the move instead. This helper is for actions
    /// whose affected objects are still available after resolution, such as token
    /// creation, damage to permanents, and counter changes.
    pub fn with_affected_objects_from_game(self, game: &GameState, objects: Vec<ObjectId>) -> Self {
        if objects.is_empty() {
            return self;
        }
        let memory = Self::object_memory_from_ids(game, &objects);
        self.with_affected_objects(objects)
            .with_affected_object_memory(memory)
    }

    /// Record chosen object ids and their current object memory in one step.
    pub fn with_chosen_objects_from_game(self, game: &GameState, objects: Vec<ObjectId>) -> Self {
        if objects.is_empty() {
            return self;
        }
        let memory = Self::object_memory_from_ids(game, &objects);
        self.with_execution_fact(ExecutionFact::ChosenObjects(objects))
            .with_chosen_object_memory(memory)
    }

    /// Record chosen object last-known information for later dynamic values.
    pub fn with_chosen_object_memory(self, memory: Vec<ObjectSnapshot>) -> Self {
        if memory.is_empty() {
            self
        } else {
            self.with_execution_fact(ExecutionFact::ChosenObjectMemory(memory))
        }
    }

    /// Record affected object last-known information for later dynamic values.
    pub fn with_affected_object_memory(self, memory: Vec<ObjectSnapshot>) -> Self {
        if memory.is_empty() {
            self
        } else {
            self.with_execution_fact(ExecutionFact::AffectedObjectMemory(memory))
        }
    }

    /// Record per-player counts produced by an iterating effect.
    pub fn with_player_counts(self, counts: Vec<(PlayerId, i64)>) -> Self {
        if counts.is_empty() {
            self
        } else {
            self.with_execution_fact(ExecutionFact::PlayerCounts(counts))
        }
    }

    /// Record affected object memory partitioned by the player whose iteration produced it.
    pub fn with_player_affected_object_memory(
        self,
        partitions: Vec<(PlayerId, Vec<ObjectSnapshot>)>,
    ) -> Self {
        if partitions.is_empty() {
            self
        } else {
            self.with_execution_fact(ExecutionFact::PlayerAffectedObjectMemory(partitions))
        }
    }

    pub fn set_status(&mut self, status: OutcomeStatus) {
        if let Some(original) = self.instruction_result.as_deref_mut() {
            original.set_status(status);
        }
        self.status = status;
    }

    pub fn set_value(&mut self, value: OutcomeValue) {
        if let Some(original) = self.instruction_result.as_deref_mut() {
            original.set_value(value.clone());
        }
        self.value = value;
    }

    /// Original instruction data for tags, object references and "this way"
    /// follow-ups. Replacement observers use the enclosing complete outcome.
    pub fn instruction_result(&self) -> &Self {
        match self.instruction_result.as_deref() {
            Some(outcome) => outcome.instruction_result(),
            None => self,
        }
    }

    /// The preceding authored instruction's retained attachment result only.
    pub fn entry_attachments(&self) -> Option<Vec<EntryAttachmentReceipt>> {
        let mut found = false;
        let mut receipts = Vec::new();
        for fact in &self.instruction_result().execution_facts {
            if let ExecutionFact::EntryAttachments(values) = fact {
                found = true;
                receipts.extend(values.iter().cloned());
            }
        }
        if found { return Some(receipts); }
        // No entry happened: a skipped/prevented instruction has no identities
        // to attach. A nonempty object result without receipts is incomplete.
        match &self.instruction_result().value {
            OutcomeValue::None | OutcomeValue::Count(0) => Some(Vec::new()),
            OutcomeValue::Objects(ids) if ids.is_empty() => Some(Vec::new()),
            _ => None,
        }
    }

    /// Observe replacement payloads without changing the authored instruction's
    /// result or letting their object memories become that instruction's result.
    pub fn aggregate_replacement_outcomes(
        original: Self,
        replacements: impl IntoIterator<Item = Self>,
    ) -> Self {
        let replacements = replacements.into_iter().collect::<Vec<_>>();
        if replacements.iter().all(|outcome| {
            outcome.status == OutcomeStatus::Succeeded
                && matches!(outcome.value, OutcomeValue::None)
                && outcome.events.is_empty()
                && outcome.execution_facts.is_empty()
                && outcome.instruction_result.is_none()
        }) {
            return original;
        }
        let instruction_result = Box::new(original.instruction_result().clone());
        let status = original.status;
        let value = original.value.clone();
        let mut outcome = Self::aggregate(std::iter::once(original).chain(replacements));
        outcome.status = status;
        outcome.value = value;
        outcome.instruction_result = Some(instruction_result);
        outcome
    }

    /// Aggregate multiple outcomes into a single outcome.
    ///
    /// Events and execution facts are concatenated from all child outcomes.
    /// Status/value are derived conservatively and will only retain a single
    /// meaningful payload when the composed outcomes agree on it.
    pub fn aggregate(outcomes: impl IntoIterator<Item = EffectOutcome>) -> Self {
        Self::aggregate_with_summary(outcomes, Self::derive_summary)
    }

    /// Preserve every child observation while projecting the enclosing
    /// instruction's authored result. Replacement payload summaries never
    /// become the primary instruction result by accident.
    pub fn aggregate_with_primary_result(
        primary: EffectOutcome,
        children: impl IntoIterator<Item = EffectOutcome>,
    ) -> Self {
        let status = primary.status;
        let value = primary.value.clone();
        let mut outcome = Self::aggregate(std::iter::once(primary).chain(children));
        outcome.status = status;
        outcome.value = value.clone();
        if let Some(original) = outcome.instruction_result.as_deref_mut() {
            original.status = status;
            original.value = value;
        }
        outcome
    }

    /// Keep the authored result frame while the action owner supplies the
    /// authoritative chronological observations. Routing views must never be
    /// concatenated into history alongside that owner's shared outputs.
    pub(crate) fn with_authoritative_observations(mut self, observations: Self) -> Self {
        if self.instruction_result.is_none() {
            self.instruction_result = Some(Box::new(self.clone()));
        }
        self.events = observations.events;
        self.execution_facts = observations.execution_facts;
        self
    }

    /// Copy only an instruction's authored status/value, so its observations
    /// can be supplied exactly once as a child of a composed outcome.
    pub fn summary_projection(&self) -> Self {
        let original = self.instruction_result();
        let mut summary = Self::resolved();
        summary.status = original.status;
        summary.value = original.value.clone();
        summary
    }

    /// Original successful objects of one action, deduplicated across
    /// batch and per-object observations. Auxiliary replacement programs
    /// are excluded by the instruction result boundary.
    pub fn action_objects(
        &self,
        action: PriorEffectAction,
        player: Option<PlayerId>,
    ) -> Vec<&ObjectSnapshot> {
        if action == PriorEffectAction::Affected {
            let objects: Vec<&ObjectSnapshot> = if let Some(player) = player {
                self.player_affected_object_memory().unwrap_or_default().iter()
                    .filter(|(actor, _)| *actor == player).flat_map(|(_, objects)| objects).collect()
            } else {
                self.affected_object_memory().unwrap_or_default().iter().collect()
            };
            let mut seen = std::collections::HashSet::new();
            return objects.into_iter().filter(|object| seen.insert(object.stable_id)).collect();
        }
        let mut seen = std::collections::HashSet::new();
        self.instruction_result()
            .execution_facts
            .iter()
            .filter_map(|fact| match fact {
                ExecutionFact::ActionObjects {
                    action: observed,
                    player: actor,
                    objects,
                } if *observed == action && player.is_none_or(|player| *actor == Some(player)) => {
                    Some(objects)
                }
                _ => None,
            })
            .flatten()
            .filter(|snapshot| seen.insert(snapshot.stable_id))
            .collect()
    }

    /// Aggregate repeated homogeneous outcomes into a single outcome.
    ///
    /// This is intended for iterator-style composition (`for each`, `for each player`,
    /// and similar constructs) where summing `Count(n)` child summaries remains
    /// semantically meaningful. Mixed non-count summaries still fall back to the
    /// conservative aggregate behavior.
    pub fn aggregate_summing_counts(outcomes: impl IntoIterator<Item = EffectOutcome>) -> Self {
        Self::aggregate_with_summary(outcomes, Self::derive_summary_summing_counts)
    }

    /// Check if something happened using the full outcome payload.
    pub fn something_happened(&self) -> bool {
        EffectPredicate::Happened.evaluate_outcome(self)
    }

    /// Get the count value, or zero if not a Count result.
    pub fn count_or_zero(&self) -> i64 {
        self.value.count_or_zero()
    }

    /// Get the count value if this is a Count result.
    pub fn as_count(&self) -> Option<i64> {
        self.value.as_count()
    }

    /// Access explicit object IDs returned by the compatibility summary.
    pub fn explicit_objects(&self) -> Option<&[ObjectId]> {
        self.value.objects()
    }

    pub fn mana(&self) -> Option<&[ManaSymbol]> {
        self.value.mana_added()
    }

    /// Access object IDs captured as chosen objects.
    pub fn chosen_objects(&self) -> Option<&[ObjectId]> {
        self.instruction_result()
            .execution_facts
            .iter()
            .find_map(|fact| match fact {
                ExecutionFact::ChosenObjects(ids) => Some(ids.as_slice()),
                _ => None,
            })
    }

    /// Access current object identities explicitly produced by the effect.
    pub fn result_objects(&self) -> Option<&[ObjectId]> {
        self.instruction_result()
            .execution_facts
            .iter()
            .find_map(|fact| match fact {
                ExecutionFact::ResultObjects(ids) => Some(ids.as_slice()),
                _ => None,
            })
    }

    /// Access object IDs captured as affected objects.
    pub fn affected_objects(&self) -> Option<&[ObjectId]> {
        self.instruction_result()
            .execution_facts
            .iter()
            .find_map(|fact| match fact {
                ExecutionFact::AffectedObjects(ids) => Some(ids.as_slice()),
                _ => None,
            })
    }

    /// Access frozen destination objects exported by this instruction.
    pub fn result_object_memory(&self) -> Option<&[ObjectSnapshot]> {
        self.instruction_result()
            .execution_facts
            .iter()
            .find_map(|fact| match fact {
                ExecutionFact::ResultObjectMemory(memory) => Some(memory.as_slice()),
                _ => None,
            })
    }

    /// Access chosen object last-known information captured during execution.
    pub fn chosen_object_memory(&self) -> Option<&[ObjectSnapshot]> {
        self.instruction_result()
            .execution_facts
            .iter()
            .find_map(|fact| match fact {
                ExecutionFact::ChosenObjectMemory(memory) => Some(memory.as_slice()),
                _ => None,
            })
    }

    /// Access affected object last-known information captured during execution.
    pub fn affected_object_memory(&self) -> Option<&[ObjectSnapshot]> {
        self.instruction_result()
            .execution_facts
            .iter()
            .find_map(|fact| match fact {
                ExecutionFact::AffectedObjectMemory(memory) => Some(memory.as_slice()),
                _ => None,
            })
    }

    /// Access per-player count partitions captured during execution.
    pub fn player_counts(&self) -> Option<&[(PlayerId, i64)]> {
        self.instruction_result()
            .execution_facts
            .iter()
            .find_map(|fact| match fact {
                ExecutionFact::PlayerCounts(counts) => Some(counts.as_slice()),
                _ => None,
            })
    }

    /// Access affected object memory partitioned by iterated player.
    pub fn player_affected_object_memory(&self) -> Option<&[(PlayerId, Vec<ObjectSnapshot>)]> {
        self.instruction_result()
            .execution_facts
            .iter()
            .find_map(|fact| match fact {
                ExecutionFact::PlayerAffectedObjectMemory(memory) => Some(memory.as_slice()),
                _ => None,
            })
    }

    /// Access explicit object IDs returned by the outcome payload.
    pub fn objects(&self) -> Option<&[ObjectId]> {
        self.explicit_objects()
    }

    /// Preferred object IDs for downstream runtime consumers.
    ///
    /// This uses explicit object payloads first, then falls back to
    /// chosen/affected object facts so callers do not need to pattern-match on
    /// the compatibility summary directly.
    pub fn output_objects(&self) -> &[ObjectId] {
        self.explicit_objects()
            .or_else(|| self.result_objects())
            .or_else(|| self.chosen_objects())
            .or_else(|| self.affected_objects())
            .unwrap_or(&[])
    }

    /// The first preferred object ID, if one exists.
    pub fn first_output_object(&self) -> Option<ObjectId> {
        self.output_objects().first().copied()
    }

    /// Access the preserved execution facts.
    pub fn execution_facts(&self) -> &[ExecutionFact] {
        &self.execution_facts
    }

    /// Returns true when any execution fact matches the predicate.
    pub fn has_execution_fact(&self, predicate: impl Fn(&ExecutionFact) -> bool) -> bool {
        self.execution_facts.iter().any(predicate)
    }

    /// Iterate over emitted events of a specific concrete type.
    pub fn events_of_type<T: 'static>(&self) -> impl Iterator<Item = &T> {
        self.events.iter().filter_map(|event| event.downcast::<T>())
    }

    /// Returns true when any emitted marker-change event matches the predicate.
    pub fn has_marker_change(
        &self,
        predicate: impl Fn(&crate::events::MarkersChangedEvent) -> bool,
    ) -> bool {
        self.events_of_type::<crate::events::MarkersChangedEvent>()
            .any(predicate)
    }

    /// Sum marker-change amounts matching the predicate.
    pub fn total_marker_changes(
        &self,
        predicate: impl Fn(&crate::events::MarkersChangedEvent) -> bool,
    ) -> u32 {
        self.events_of_type::<crate::events::MarkersChangedEvent>()
            .filter(|event| predicate(event))
            .map(|event| event.amount)
            .sum()
    }
}

impl Default for EffectOutcome {
    fn default() -> Self {
        Self::resolved()
    }
}

// ============================================================================
// Effect Predicates (for conditional effects)
// ============================================================================

pub trait EffectPredicateRuntimeExt {
    /// Evaluate this predicate against a full effect outcome.
    fn evaluate_outcome(&self, outcome: &EffectOutcome) -> bool;
}

fn prior_result_filter_has_lki_constraints(filter: &ObjectFilter) -> bool {
    !filter.card_types.is_empty()
        || !filter.all_card_types.is_empty()
        || !filter.excluded_card_types.is_empty()
        || !filter.subtypes.is_empty()
        || !filter.excluded_subtypes.is_empty()
        || filter.token
        || filter.nontoken
}

fn prior_result_memory_matches_filter(memory: &ObjectSnapshot, filter: &ObjectFilter) -> bool {
    if !filter.card_types.is_empty()
        && !filter
            .card_types
            .iter()
            .any(|card_type| memory.card_types.contains(card_type))
    {
        return false;
    }
    if !filter
        .all_card_types
        .iter()
        .all(|card_type| memory.card_types.contains(card_type))
    {
        return false;
    }
    if filter
        .excluded_card_types
        .iter()
        .any(|card_type| memory.card_types.contains(card_type))
    {
        return false;
    }
    if !filter.subtypes.is_empty()
        && !filter
            .subtypes
            .iter()
            .any(|subtype| memory.subtypes.contains(subtype))
    {
        return false;
    }
    if filter
        .excluded_subtypes
        .iter()
        .any(|subtype| memory.subtypes.contains(subtype))
    {
        return false;
    }
    if filter.token && !memory.is_token {
        return false;
    }
    if filter.nontoken && memory.is_token {
        return false;
    }
    true
}

impl EffectPredicateRuntimeExt for EffectPredicate {
    fn evaluate_outcome(&self, outcome: &EffectOutcome) -> bool {
        // Follow-ups ask about this instruction, not an auxiliary replacement
        // program's independent acceptance, failure or observed event.
        let outcome = outcome.instruction_result();
        match self {
            Self::ChoiceUnavailable => outcome.has_execution_fact(|fact| matches!(fact, ExecutionFact::ChoiceAvailability { available: false })),
            Self::NamedActionCompleted {label}=>outcome.events.iter().any(|event|
                event.completed_action_provenance().is_some()
                    && event.downcast::<crate::events::NamedActionEvent>().is_some_and(|action|action.label.eq_ignore_ascii_case(label.trim()))),
            Self::Succeeded => outcome.status.is_success(),
            Self::Failed => outcome.status.is_failure(),
            Self::Happened => {
                // Sequential wrappers retain events from steps that happened
                // before their terminal action. An explicit terminal failure
                // must win over those earlier events when a follow-up asks
                // whether the wrapped action happened ("if you do").
                if outcome.status.is_failure()
                    || outcome.has_execution_fact(|fact| {
                        matches!(
                            fact,
                            ExecutionFact::Declined
                                | ExecutionFact::TargetInvalid
                                | ExecutionFact::Prevented
                                | ExecutionFact::Protected
                                | ExecutionFact::Impossible
                        )
                    })
                {
                    return false;
                }
                if outcome.execution_facts.iter().any(|fact| {
                    matches!(
                        fact,
                        ExecutionFact::ManaPaid { .. } | ExecutionFact::Accepted
                    )
                }) {
                    return true;
                }
                if let Some(coin_flip) = outcome.execution_facts.iter().find_map(|fact| {
                    let ExecutionFact::CoinFlip { winner, loser, .. } = fact else {
                        return None;
                    };
                    Some(winner.is_some() && loser.is_none())
                }) {
                    return coin_flip;
                }
                if !outcome.events.is_empty() {
                    return true;
                }
                outcome.status == OutcomeStatus::Replaced
                    || (outcome.status == OutcomeStatus::Succeeded
                        && (matches!(outcome.value, OutcomeValue::None)
                            || outcome.value.something_happened()))
            }
            Self::DidNotHappen => !Self::Happened.evaluate_outcome(outcome),
            Self::SearchedLibrary => outcome.events.iter().any(|event| {
                event
                    .downcast::<crate::events::SearchLibraryEvent>()
                    .is_some()
            }),
            Self::HappenedNotReplaced => {
                Self::Happened.evaluate_outcome(outcome)
                    && !outcome.has_execution_fact(|fact| matches!(fact, ExecutionFact::Replaced))
                    && outcome.status != OutcomeStatus::Replaced
            }
            Self::ExcessDamageDealt => {
                outcome.has_execution_fact(|fact| matches!(fact, ExecutionFact::ExcessDamageDealt))
            }
            // Excess damage to a recipient that was a creature as the damage
            // was dealt (the pre-damage recipient receipt), CR 120.4a.
            Self::ExcessDamageDealtToCreature => outcome
                .events_of_type::<crate::events::DamageEvent>()
                .any(|event| {
                    event.excess_damage > 0
                        && matches!(event.target, crate::events::DamageTarget::Object(id)
                            if outcome.has_execution_fact(|fact| matches!(
                                fact,
                                ExecutionFact::DamageRecipientBefore(DamageRecipientBefore::Object {
                                    object,
                                    was_creature: true,
                                    ..
                                }) if *object == id
                            )))
                }),
            Self::DealtDamageToPlayer => outcome
                .events_of_type::<crate::events::DamageEvent>()
                .any(|event| {
                    event.amount > 0
                        && matches!(event.target, crate::events::DamageTarget::Player(_))
                }),
            // Only the excess redirect makes a creature-targeted instruction
            // assign damage to a player. The recipient receipt is captured
            // before prevention, so a prevented redirect still counts.
            Self::ExcessDamageRedirected => {
                outcome.has_execution_fact(|fact| {
                    matches!(
                        fact,
                        ExecutionFact::DamageRecipientBefore(DamageRecipientBefore::Player { .. })
                    )
                }) && outcome.has_execution_fact(|fact| {
                    matches!(
                        fact,
                        ExecutionFact::DamageRecipientBefore(DamageRecipientBefore::Object {
                            was_creature: true,
                            ..
                        })
                    )
                })
            }
            Self::AffectedObjectMatchesCardType { card_type, negated } => {
                outcome.affected_object_memory().is_some_and(|memories| {
                    memories
                        .iter()
                        .any(|memory| memory.card_types.contains(card_type) != *negated)
                })
            }
            // This predicate requires both the resolving player's identity
            // and the producer's per-player partitions. The context-aware
            // `IfEffect` evaluator handles it.
            Self::PlayerAffectedObjectHasGreatestManaValue { .. }
            | Self::PlayerActionObjectHasGreatestManaValue { .. }
            | Self::AffectedObjectsShare { .. }
            | Self::ResultObjectsMatch { .. }
            | Self::ExcessDamageDealtToObjectMatching(_) => false,
            Self::PriorEffectResult(surface) => {
                if surface.negated {
                    let mut positive = surface.clone();
                    positive.negated = false;
                    return !Self::PriorEffectResult(positive).evaluate_outcome(outcome);
                }
                if surface.action == crate::effect::PriorEffectAction::Copied {
                    return crate::effects::outcome_recording::action_objects(outcome, surface.action, None)
                        .is_some_and(|objects| objects.len() >= surface.required_count.unwrap_or(1) as usize);
                }
                if matches!(
                    surface.action,
                    crate::effect::PriorEffectAction::CountersMoved(_)
                ) {
                    return outcome.count_or_zero() > 0;
                }
                if surface.action == crate::effect::PriorEffectAction::Died {
                    let count = outcome.affected_object_memory().unwrap_or_default().iter()
                        .filter(|memory| memory.card_types.contains(&crate::types::CardType::Creature)
                            && prior_result_memory_matches_filter(memory, &surface.filter)
                            && (outcome.execution_facts.iter().any(|fact|
                                matches!(fact, crate::effect::ExecutionFact::ObjectsDied(ids) if ids.contains(&memory.object_id)))
                            || outcome.events_of_type::<crate::events::ZoneChangeEvent>().any(|event|
                                event.from == crate::zone::Zone::Battlefield
                                    && event.to == crate::zone::Zone::Graveyard
                                    && event.objects.contains(&memory.object_id))))
                        .count();
                    return count >= surface.required_count.unwrap_or(1) as usize;
                }
                if surface.action == crate::effect::PriorEffectAction::PutIntoHand {
                    // The context-aware If owner additionally selects the actor.
                    let count = outcome
                        .execution_facts
                        .iter()
                        .filter_map(|fact| {
                            let ExecutionFact::CardsPutIntoHand { cards, .. } = fact else {
                                return None;
                            };
                            Some(cards)
                        })
                        .flatten()
                        .filter(|card| prior_result_memory_matches_filter(card, &surface.filter))
                        .count();
                    return count >= surface.required_count.unwrap_or(1) as usize;
                }
                if !prior_result_filter_has_lki_constraints(&surface.filter) {
                    // CR 701.19a / 701.8a: regeneration (or a shield counter)
                    // replaces the destruction, so a regenerated permanent
                    // wasn't "destroyed this way". Destroy effects remember
                    // exactly the permanents they destroyed.
                    if surface.action == crate::effect::PriorEffectAction::Destroyed {
                        if let Some(memories) = outcome.affected_object_memory() {
                            return !memories.is_empty();
                        }
                        return outcome.status != OutcomeStatus::Replaced
                            && Self::Happened.evaluate_outcome(outcome);
                    }
                    if surface.action == crate::effect::PriorEffectAction::Drawn {
                        let drawn: u32 = outcome
                            .events_of_type::<crate::events::CardsDrawnEvent>()
                            .map(|event| event.amount())
                            .sum();
                        return drawn >= surface.required_count.unwrap_or(1);
                    }
                    return Self::Happened.evaluate_outcome(outcome);
                }
                outcome.affected_object_memory().is_some_and(|memories| {
                    memories
                        .iter()
                        .any(|memory| prior_result_memory_matches_filter(memory, &surface.filter))
                })
            }
            Self::Value(cmp) => outcome.as_count().is_some_and(|n| cmp.evaluate_wide(n)),
            Self::Chosen => {
                !outcome.has_execution_fact(|fact| matches!(fact, ExecutionFact::Declined))
            }
            Self::WasDeclined => {
                outcome.has_execution_fact(|fact| matches!(fact, ExecutionFact::Declined))
                    || outcome.status == OutcomeStatus::Declined
            }
        }
    }
}

// ============================================================================
// Values
// ============================================================================

pub use ironsmith_core::value_model::{
    AttachmentConditionHost, Condition, EffectMetric, EffectMetricSource, ManaSpendPermission,
    ManaSpendScope, PermanentLeftBattlefieldControlSurface, PriorEffectAction,
    PriorEffectMetricQuery, Restriction, SourceCounterThresholdSurface, TaggedObjectMatchMode,
    TurnHistoryCount, Value,
};

pub(crate) trait RestrictionExt {
    fn apply(
        &self,
        game: &mut crate::game_state::GameState,
        tracker: &mut crate::game_state::CantEffectTracker,
        controller: crate::ids::PlayerId,
        source: Option<crate::ids::ObjectId>,
        iterated_player: Option<crate::ids::PlayerId>,
    ) {
        self.apply_with_tagged_objects(
            game,
            tracker,
            controller,
            source,
            iterated_player,
            &std::collections::HashMap::new(),
        );
    }

    fn apply_with_tagged_objects(
        &self,
        game: &mut crate::game_state::GameState,
        tracker: &mut crate::game_state::CantEffectTracker,
        controller: crate::ids::PlayerId,
        source: Option<crate::ids::ObjectId>,
        iterated_player: Option<crate::ids::PlayerId>,
        tagged_objects: &std::collections::HashMap<TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    );
}

impl RestrictionExt for Restriction {
    fn apply_with_tagged_objects(
        &self,
        game: &mut crate::game_state::GameState,
        tracker: &mut crate::game_state::CantEffectTracker,
        controller: crate::ids::PlayerId,
        source: Option<crate::ids::ObjectId>,
        iterated_player: Option<crate::ids::PlayerId>,
        tagged_objects: &std::collections::HashMap<TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    ) {
        use crate::game_loop::player_matches_filter_with_combat;

        let combat = game.combat.as_ref();
        let mut ctx = game
            .filter_context_for_combat(controller, source, None, None)
            .with_iterated_player(iterated_player)
            .with_tagged_objects(tagged_objects);
        // "Enchanted player may ..." (an Aura attached to a player): the
        // restriction's scoped player is the Aura's current attachment.
        if let Some(crate::object::AttachmentTarget::Player(player)) =
            source.and_then(|source| game.object(source)).and_then(|object| object.attached_to)
        {
            ctx.tagged_players.entry("enchanted".into()).or_insert_with(|| vec![player]);
        }
        // In a coordinated restriction on an enchanted/equipped object,
        // "its activated abilities" refers to the same host. Preserve any
        // more specific instruction-local binding.
        if let Restriction::ActivateAbilitiesOf(filter) | Restriction::ActivateNonManaAbilitiesOf(filter) = self
            && filter.tagged_constraints.iter().any(|constraint| constraint.tag.as_str() == "__it__")
            && !ctx.tagged_objects.contains_key("__it__")
            && let Some(crate::object::AttachmentTarget::Object(host)) =
                source.and_then(|source| game.object(source)).and_then(|object| object.attached_to)
            && let Some(host) = game.object(host)
        {
            ctx.tagged_objects.insert("__it__".into(), vec![crate::snapshot::ObjectSnapshot::from_object(host, game)]);
        }
        let affected = game.range_players_for_source(controller, source);
        fn needs_turn_history(filter: &crate::target::PlayerFilter) -> bool {
            match filter {
                crate::target::PlayerFilter::TurnHistory(_) => true,
                crate::target::PlayerFilter::Excluding { base, excluded } => {
                    needs_turn_history(base) || needs_turn_history(excluded)
                }
                _ => false,
            }
        }
        let player_matches_restriction_filter =
            |player_id, filter: &crate::target::PlayerFilter| {
                // Restrictions based on earlier attacks still apply after
                // combat is over, including an intersection with "opponents".
                if needs_turn_history(filter) {
                    return affected.as_ref().is_none_or(|players| players.contains(&player_id))
                        && crate::filter::player_filter_matches_game(filter, player_id, game, &ctx);
                }
                // A restriction on an attacking source's defending player
                // follows that attack, including an attack on a planeswalker.
                // Other simultaneous attackers may have different defenders.
                if matches!(filter, crate::target::PlayerFilter::Defending)
                    && let (Some(combat), Some(attacker)) = (combat, source)
                    && let Some(defender) = crate::combat_state::defending_player_for_attacker(game, combat, attacker)
                {
                    return defender == player_id
                        && affected.as_ref().is_none_or(|players| players.contains(&player_id));
                }
                affected.as_ref().is_none_or(|players| players.contains(&player_id))
                    && (filter.matches_player(player_id, &ctx)
                    || player_matches_filter_with_combat(
                        player_id, filter, game, controller, combat,
                    ))
            };

        match self {
            Restriction::MoveBetweenZones { from, to, initial_state, cards_only } => {
                tracker.cant_move_between_zones.push((*from, *to, *initial_state, *cards_only));
            }
            Restriction::AdditionalLandPlays(filter, count) => {
                let affected_players: Vec<_> = game
                    .players
                    .iter()
                    .filter(|player| {
                        player.is_in_game() && player_matches_restriction_filter(player.id, filter)
                    })
                    .map(|player| player.id)
                    .collect();
                for player_id in affected_players {
                    // This is an output of restriction refresh, like the base
                    // value reset in update_cant_effects, not a player input.
                    // Using player_mut would invalidate the refresh itself.
                    if let Some(player) = game
                        .players
                        .get_mut_for_derived_update()
                        .get_mut(player_id.index())
                    {
                        player.land_plays_per_turn =
                            player.land_plays_per_turn.saturating_add(*count);
                    }
                }
            }
            Restriction::NoMaximumHandSize(filter) => {
                let affected_players: Vec<_> = game
                    .players
                    .iter()
                    .filter(|player| {
                        player.is_in_game() && player_matches_restriction_filter(player.id, filter)
                    })
                    .map(|player| player.id)
                    .collect();
                for player_id in affected_players {
                    if let Some(player) = game
                        .players
                        .get_mut_for_derived_update()
                        .get_mut(player_id.index())
                    {
                        player.max_hand_size = i32::MAX;
                    }
                }
            }
            Restriction::ReduceMaximumHandSize(filter, amount) => {
                let affected_players: Vec<_> = game
                    .players
                    .iter()
                    .filter(|player| {
                        player.is_in_game() && player_matches_restriction_filter(player.id, filter)
                    })
                    .map(|player| player.id)
                    .collect();
                let reduction = (*amount).min(i32::MAX as u32) as i32;
                for player_id in affected_players {
                    if let Some(player) = game
                        .players
                        .get_mut_for_derived_update()
                        .get_mut(player_id.index())
                        && player.max_hand_size != i32::MAX
                    {
                        player.max_hand_size = player.max_hand_size.saturating_sub(reduction);
                    }
                }
            }
            Restriction::AttackPermanents {
                attackers,
                permanents,
            } => {
                let banned = game
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|id| {
                        game.object(*id)
                            .is_some_and(|object| permanents.matches(object, &ctx, game))
                    })
                    .collect::<Vec<_>>();
                if banned.is_empty() {
                    return;
                }
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && attackers.matches(obj, &ctx, game)
                    {
                        tracker
                            .cant_attack_permanents
                            .entry(obj_id)
                            .or_default()
                            .extend(banned.iter().copied());
                    }
                }
            }
            Restriction::ActivateAbilities(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_activate_abilities.insert(player.id);
                    }
                }
            }
            Restriction::DrawFromBottom(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.draws_from_bottom.insert(player.id);
                    }
                }
            }
            Restriction::GainLife(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_gain_life.insert(player.id);
                    }
                }
            }
            Restriction::LoseUnspentMana(filter, color) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker
                            .dont_lose_unspent_mana
                            .entry(player.id)
                            .or_default()
                            .insert(*color);
                    }
                }
            }
            Restriction::SearchOwnLibraryFromOwnEffects(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker
                            .cant_search_own_library_from_own_effects
                            .insert(player.id);
                    }
                }
            }
            Restriction::CastOrActivatePayments { player: filter, pay_life, sacrifice, exempt_mana_abilities } => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cast_or_activate_payment_restrictions.push(crate::game_state::ScopedCastOrActivatePaymentRestriction {
                            iterated_player, payer: player.id, controller, source, pay_life: *pay_life,
                            exempt_mana_abilities: *exempt_mana_abilities,
                            sacrifice: sacrifice.clone(), tagged_objects: tagged_objects.clone(),
                        });
                    }
                }
            }
            Restriction::SearchLibraries(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_search.insert(player.id);
                    }
                }
            }
            Restriction::CastSpellsMatching(filter, spell_filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        if spell_filter.name.as_deref() == Some("{chosen name}") {
                            if let Some(source) = source
                                && let Some(chosen_names) = game.chosen_named_option(source)
                            {
                                for chosen_name in chosen_names.lines().map(str::trim) {
                                    if !chosen_name.is_empty() {
                                        let mut resolved_filter = spell_filter.clone();
                                        resolved_filter.name = Some(chosen_name.to_string());
                                        tracker.add_scoped_cant_cast_filter(
                                            player.id,
                                            crate::game_state::CastRestrictionFilter {
                                                source_number_owner: None,
                                                filter: resolved_filter,
                                                source: Some(source),
                                                controller: Some(controller),
                                                iterated_player,
                                                tagged_objects: tagged_objects.clone(),
                                            },
                                        );
                                    }
                                }
                            }
                        } else {
                            tracker.add_scoped_cant_cast_filter(
                                player.id,
                                crate::game_state::CastRestrictionFilter {
                                    source_number_owner: None,
                                    filter: spell_filter.clone(),
                                    source,
                                    controller: Some(controller),
                                    iterated_player,
                                    tagged_objects: tagged_objects.clone(),
                                },
                            );
                        }
                    }
                }
            }
            Restriction::PlayLandsMatching(player_filter, land_filter) => {
                // "lands with the chosen names can't be played" (Null
                // Chamber): one prohibition per name recorded on the source.
                let land_filters: Vec<crate::target::ObjectFilter> =
                    if land_filter.name.as_deref() == Some("{chosen name}") {
                        source
                            .and_then(|source| game.chosen_named_option(source))
                            .map(|names| {
                                names
                                    .lines()
                                    .map(str::trim)
                                    .filter(|name| !name.is_empty())
                                    .map(|name| {
                                        let mut resolved = land_filter.clone();
                                        resolved.name = Some(name.to_string());
                                        resolved
                                    })
                                    .collect()
                            })
                            .unwrap_or_default()
                    } else {
                        vec![land_filter.clone()]
                    };
                for land_filter in land_filters {
                let restriction = crate::game_state::LandPlayRestrictionFilter {
                    filter: land_filter,
                    source,
                    controller,
                    iterated_player,
                    tagged_objects: tagged_objects.clone(),
                };
                for player in &game.players {
                    if player.is_in_game()
                        && player_matches_restriction_filter(player.id, player_filter)
                        && ctx
                            .players_in_range
                            .as_ref()
                            .is_none_or(|players| players.contains(&player.id))
                    {
                        tracker
                            .cant_play_land_filters
                            .entry(player.id)
                            .or_default()
                            .push(restriction.clone());
                    }
                }
                }
            }
            Restriction::ActivateLoyaltyAbilitiesOf(filter) => {
                for &id in &game.battlefield {
                    if let Some(object) = game.object(id)
                        && !game.is_phased_out(id)
                        && filter.matches(object, &ctx, game)
                    {
                        tracker.cant_activate_loyalty_abilities_of.insert(id);
                    }
                }
            }
            Restriction::ActivateKeywordAbilitiesOf { filter, keyword } => {
                for &id in &game.battlefield {
                    if let Some(object) = game.object(id)
                        && !game.is_phased_out(id)
                        && filter.matches(object, &ctx, game)
                    {
                        tracker.cant_activate_keyword_abilities_of.insert((id, *keyword));
                    }
                }
            }
            Restriction::CastSpellsOnlyAsSorcery(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cast_spells_only_as_sorcery.insert(player.id);
                    }
                }
            }
            Restriction::ActivateNonManaAbilities(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_activate_non_mana_abilities.insert(player.id);
                    }
                }
            }
            Restriction::DamageAsThoughInfect(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.damage_as_though_infect.insert(player.id);
                    }
                }
            }
            Restriction::ActivateNonManaNonLoyaltyAbilities(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker
                            .cant_activate_non_mana_non_loyalty_abilities
                            .insert(player.id);
                    }
                }
            }
            Restriction::ActivateAbilitiesOf(filter) | Restriction::ActivateNonManaAbilitiesOf(filter) => {
                // Rules referring to sources with a chosen name follow the source
                // into every zone. Unqualified creature/artifact bans apply to permanents.
                fn includes_other_zones(filter: &ObjectFilter) -> bool {
                    filter.zone.is_some_and(|zone| zone != Zone::Battlefield)
                        || filter.name.as_deref() == Some("{chosen name}")
                        || filter.any_of.iter().any(includes_other_zones)
                }
                let prohibited = if matches!(self, Restriction::ActivateAbilitiesOf(_)) {
                    &mut tracker.cant_activate_abilities_of
                } else {
                    &mut tracker.cant_activate_non_mana_abilities_of
                };
                let mut visit = |object: &crate::object::Object| {
                    if !game.is_phased_out(object.id) && filter.matches(object, &ctx, game) {
                        prohibited.insert(object.id);
                    }
                };
                if includes_other_zones(filter) {
                    for object in game.objects_in_deterministic_order() {
                        visit(object);
                    }
                } else {
                    for &id in &game.battlefield {
                        if let Some(object) = game.object(id) { visit(object); }
                    }
                }
            }
            Restriction::ActivateTapAbilitiesOf(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_activate_tap_abilities_of.insert(obj_id);
                    }
                }
            }
            Restriction::CastMoreThanOneSpellEachTurn(filter, spell_filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.add_cast_limit_filter(player.id, spell_filter.clone());
                    }
                }
            }
            Restriction::CastMoreThanNSpellsEachTurn {
                player: filter,
                spells,
                maximum,
                ..
            } => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.add_counted_cast_limit(player.id, spells.clone(), *maximum);
                    }
                }
            }
            Restriction::DrawCards(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_draw.insert(player.id);
                    }
                }
            }
            Restriction::DrawExtraCards(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_draw_extra_cards.insert(player.id);
                    }
                }
            }
            Restriction::PoisonCounters(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_get_poison_counters.insert(player.id);
                    }
                }
            }
            Restriction::GetCounters(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_get_counters.insert(player.id);
                    }
                }
            }
            Restriction::RadiationGainsLife(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.radiation_gains_life.insert(player.id);
                    }
                }
            }
            Restriction::DiscardByCause { player: filter, cause } => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker
                            .cant_discard_by_cause
                            .push((player.id, cause.clone(), controller));
                    }
                }
            }
            Restriction::LoseLife(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_lose_life.insert(player.id);
                    }
                }
            }
            Restriction::DamageCauseLifeLoss(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.damage_cant_cause_life_loss.insert(player.id);
                    }
                }
            }
            Restriction::DamageReduceLifeBelowOne(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.damage_cant_reduce_life_below_one.insert(player.id);
                    }
                }
            }
            Restriction::DamageReduceLifeBelow { player: filter, floor } => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        let entry = tracker.damage_life_floor.entry(player.id).or_insert(0);
                        *entry = (*entry).max(*floor);
                    }
                }
            }
            Restriction::ChangeLifeTotal(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.life_total_cant_change.insert(player.id);
                    }
                }
            }
            Restriction::LoseGameForZeroLife(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_lose_game_for_zero_life.insert(player.id);
                    }
                }
            }
            Restriction::LoseGame(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_lose_game.insert(player.id);
                    }
                }
            }
            Restriction::WinGame(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_win_game.insert(player.id);
                    }
                }
            }
            Restriction::BecomeMonarch(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_become_monarch.insert(player.id);
                    }
                }
            }
            Restriction::VentureMoreThanOnceEachTurn(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_venture_more_than_once_each_turn.insert(player.id);
                    }
                }
            }
            Restriction::BlockWithMoreThan { player: filter, maximum } => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.limit_blocking_creatures(player.id, *maximum);
                    }
                }
            }
            Restriction::PreventDamageFrom {
                sources,
                combat_only,
            } => {
                tracker.source_damage_cant_be_prevented.push(
                    crate::game_state::SourceDamagePreventionProhibition {
                        sources: sources.clone(),
                        combat_only: *combat_only,
                        host: source,
                        controller,
                        iterated_player,
                        tagged_objects: tagged_objects.clone(),
                        recipients: None,
                        or_redirected: false,
                    },
                );
            }
            // Source- and recipient-keyed (Lava Burst): the pair is checked
            // as each damage event is proposed, so the rule keeps both
            // filters rather than a recipient set.
            Restriction::PreventDamageFromTo {
                sources,
                recipients,
                or_redirected,
            } => {
                tracker.source_damage_cant_be_prevented.push(
                    crate::game_state::SourceDamagePreventionProhibition {
                        sources: sources.clone(),
                        combat_only: false,
                        host: source,
                        controller,
                        iterated_player,
                        tagged_objects: tagged_objects.clone(),
                        recipients: Some(recipients.clone()),
                        or_redirected: *or_redirected,
                    },
                );
            }
            // Ghostly Flame: matching permanents and spells are colorless as
            // sources of damage; read through `damage_source_is_colorless`.
            Restriction::DamageSourcesAreColorless(sources) => {
                tracker.colorless_damage_sources.push(
                    crate::game_state::SourceDamagePreventionProhibition {
                        sources: sources.clone(),
                        combat_only: false,
                        host: source,
                        controller,
                        iterated_player,
                        tagged_objects: tagged_objects.clone(),
                        recipients: None,
                        or_redirected: false,
                    },
                );
            }
            Restriction::PreventDamageTo {
                recipients,
                or_redirected,
            } => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && recipients.matches(obj, &ctx, game)
                    {
                        tracker.damage_to_cant_be_prevented.insert(obj_id);
                        if *or_redirected {
                            tracker.damage_to_cant_be_redirected.insert(obj_id);
                        }
                    }
                }
            }
            Restriction::SetSchemesInMotion => tracker.schemes_cant_be_set_in_motion = true,
            Restriction::PreventDamage => {
                tracker.damage_cant_be_prevented = true;
            }
            Restriction::PreventCombatDamage => {
                tracker.combat_damage_cant_be_prevented = true;
            }
            Restriction::AllDamageAsThoughWither => {
                tracker.all_damage_as_though_wither = true;
            }
            Restriction::Attack(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_attack.insert(obj_id);
                    }
                }
            }
            Restriction::AttackPlayerOrPlaneswalkersControlledBy { attackers, player } => {
                let defenders = game
                    .players
                    .iter()
                    .filter(|player_state| {
                        player_state.is_in_game()
                            && player_matches_restriction_filter(player_state.id, player)
                    })
                    .map(|player_state| player_state.id)
                    .collect::<Vec<_>>();
                if defenders.is_empty() {
                    return;
                }

                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && attackers.matches(obj, &ctx, game)
                    {
                        tracker.add_cant_attack_defenders(obj_id, defenders.iter().copied());
                    }
                }
            }
            Restriction::AttackPlayerOrPermanentsControlledBy { attackers, player } => {
                let banned_players = game
                    .players
                    .iter()
                    .filter(|player_state| {
                        player_state.is_in_game()
                            && player_matches_restriction_filter(player_state.id, player)
                    })
                    .map(|player_state| player_state.id)
                    .collect::<Vec<_>>();
                if banned_players.is_empty() {
                    return;
                }
                // CR 508.1b: "permanents you control" covers every
                // planeswalker and battle those players control (a battle
                // they merely protect is controlled by someone else).
                let banned_permanents = game
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|id| {
                        game.object(*id).is_some_and(|object| {
                            banned_players.contains(&game.controller_of(object))
                        })
                    })
                    .collect::<Vec<_>>();
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && attackers.matches(obj, &ctx, game)
                    {
                        tracker.add_cant_attack_players(obj_id, banned_players.iter().copied());
                        if !banned_permanents.is_empty() {
                            tracker
                                .cant_attack_permanents
                                .entry(obj_id)
                                .or_default()
                                .extend(banned_permanents.iter().copied());
                        }
                    }
                }
            }
            Restriction::ObjectRule { objects, rule } => {
                if matches!(rule, ironsmith_core::ObjectRule::StationsUsingToughness) {
                    tracker.station_toughness_filters.push((controller, source, objects.clone()));
                }
                // This rule names the actual player attack target. Populate
                // only the direct-player map; defending-player restrictions
                // would also forbid attacks on their planeswalkers/battles.
                let prohibited_attack_players = if let ironsmith_core::ObjectRule::CantAttackPlayersWithLife { comparison, threshold } = rule {
                    Some(game.players.iter().filter(|player|player.is_in_game()
                        && comparison.evaluate(player.life,*threshold)).map(|player|player.id).collect::<Vec<_>>())
                } else {None};
                let viewers = match rule {
                    ironsmith_core::ObjectRule::FaceDownVisibleTo(players) => Some(
                        game.players
                            .iter()
                            .filter(|player_state| {
                                player_state.is_in_game()
                                    && player_matches_restriction_filter(player_state.id, players)
                            })
                            .map(|player_state| player_state.id)
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                };
                if viewers.as_ref().is_some_and(Vec::is_empty) {
                    return;
                }
                for &obj_id in &game.battlefield {
                    let Some(obj) = game.object(obj_id) else {
                        continue;
                    };
                    if !objects.matches(obj, &ctx, game) {
                        continue;
                    }
                    if let Some(players)=&prohibited_attack_players {
                        tracker.add_cant_attack_players(obj_id,players.iter().copied());
                    } else if let Some(viewers) = &viewers {
                        tracker
                            .face_down_viewers
                            .entry(obj_id)
                            .or_default()
                            .extend(viewers.iter().copied());
                    } else {
                        let rules = tracker.object_rules.entry(obj_id).or_default();
                        if !rules.contains(rule) {
                            rules.push(rule.clone());
                        }
                    }
                }
            }
            Restriction::AttackPlayer { attackers, player } => {
                let banned_players = game
                    .players
                    .iter()
                    .filter(|player_state| {
                        player_state.is_in_game()
                            && player_matches_restriction_filter(player_state.id, player)
                    })
                    .map(|player_state| player_state.id)
                    .collect::<Vec<_>>();
                if banned_players.is_empty() {
                    return;
                }

                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && attackers.matches(obj, &ctx, game)
                    {
                        tracker.add_cant_attack_players(obj_id, banned_players.iter().copied());
                    }
                }
            }
            Restriction::AttackYouUnlessControllerPaysPerAttacker(..) | Restriction::AttackTax(_) => {
                // The payment exception is evaluated during attacker
                // declaration. It must not be flattened into an unconditional
                // `cant_attack` entry in the derived restriction tracker.
            }
            Restriction::AttackAlone(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_attack_alone.insert(obj_id);
                    }
                }
            }
            Restriction::AttackOnlyNearestOpponentInChosenDirection { attackers } => {
                let Some(option) = source.and_then(|source| game.chosen_named_option(source)) else {
                    return;
                };
                let leftward = if option.eq_ignore_ascii_case("left") {
                    true
                } else if option.eq_ignore_ascii_case("right") {
                    false
                } else {
                    return;
                };
                let seats = game.physical_seats().iter().copied()
                    .filter(|id| game.player(*id).is_some_and(|player| player.is_in_game()))
                    .collect::<Vec<_>>();
                let len = seats.len();
                for &obj_id in &game.battlefield {
                    let Some(obj) = game.object(obj_id) else {
                        continue;
                    };
                    if !attackers.matches(obj, &ctx, game) {
                        continue;
                    }
                    let attacker = game.controller_of(obj);
                    let Some(start) = seats.iter().position(|player| *player == attacker) else {
                        continue;
                    };
                    tracker.cant_attack_battles.insert(obj_id);
                    let nearest = (1..len)
                        .map(|offset| {
                            if leftward {
                                seats[(start + offset) % len]
                            } else {
                                seats[(start + len - offset) % len]
                            }
                        })
                        .find(|player| game.are_opponents(attacker, *player));
                    let banned = seats
                        .iter()
                        .copied()
                        .filter(|player| {
                            *player != attacker
                                && Some(*player) != nearest
                                && game.are_opponents(attacker, *player)
                        })
                        .collect::<Vec<_>>();
                    if !banned.is_empty() {
                        tracker.add_cant_attack_defenders(obj_id, banned.into_iter());
                    }
                }
            }
            Restriction::AttackOnlyAlone(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.attack_only_alone.insert(obj_id);
                    }
                }
            }
            Restriction::Block(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_block.insert(obj_id);
                    }
                }
            }
            Restriction::BlockSpecificAttacker { blockers, attacker } => {
                let attacker_ids = game
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|obj_id| {
                        game.object(*obj_id)
                            .is_some_and(|obj| attacker.matches(obj, &ctx, game))
                    })
                    .collect::<Vec<_>>();
                if attacker_ids.is_empty() {
                    return;
                }

                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && blockers.matches(obj, &ctx, game)
                    {
                        let blocked = tracker
                            .cant_block_specific_attackers
                            .entry(obj_id)
                            .or_default();
                        blocked.extend(attacker_ids.iter().copied());
                    }
                }
            }
            Restriction::MustBlockSpecificAttacker { blockers, attacker } => {
                let attacker_ids = game
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|obj_id| {
                        game.object(*obj_id)
                            .is_some_and(|obj| attacker.matches(obj, &ctx, game))
                    })
                    .collect::<Vec<_>>();
                if attacker_ids.is_empty() {
                    return;
                }

                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && blockers.matches(obj, &ctx, game)
                    {
                        for &attacker_id in &attacker_ids {
                            let tally = tracker
                                .must_block_specific_attacker_counts
                                .entry((obj_id, attacker_id))
                                .or_default();
                            *tally = tally.saturating_add(1);
                        }
                        let required = tracker
                            .must_block_specific_attackers
                            .entry(obj_id)
                            .or_default();
                        required.extend(attacker_ids.iter().copied());
                    }
                }
            }
            Restriction::MaximumBlockers { filter, maximum } => {
                for &object in &game.battlefield {
                    if !game.is_phased_out(object)
                        && let Some(object) = game.object(object)
                        && filter.matches(object, &ctx, game)
                    {
                        tracker
                            .maximum_blockers
                            .entry(object.id)
                            .and_modify(|existing| *existing = (*existing).min(*maximum))
                            .or_insert(*maximum);
                    }
                }
            }
            Restriction::MustAttack(filter) => {
                for &object in &game.battlefield {
                    if !game.is_phased_out(object)
                        && let Some(object) = game.object(object)
                        && filter.matches(object, &ctx, game)
                    {
                        let tally = tracker.must_attack.entry(object.id).or_default();
                        *tally = tally.saturating_add(1);
                    }
                }
            }
            Restriction::MustAttackPlayer { attackers, player } => {
                let required = game
                    .players
                    .iter()
                    .filter(|player_state| {
                        player_state.is_in_game()
                            && player_matches_restriction_filter(player_state.id, player)
                    })
                    .map(|player_state| player_state.id)
                    .collect::<Vec<_>>();
                if required.is_empty() {
                    return;
                }
                for &object in &game.battlefield {
                    if !game.is_phased_out(object)
                        && let Some(object) = game.object(object)
                        && attackers.matches(object, &ctx, game)
                    {
                        tracker
                            .must_attack_players
                            .entry(object.id)
                            .or_default()
                            .extend(required.iter().copied());
                    }
                }
            }
            Restriction::MustBlock(filter) => {
                for &object in &game.battlefield {
                    if !game.is_phased_out(object)
                        && let Some(object) = game.object(object)
                        && filter.matches(object, &ctx, game)
                    {
                        let tally = tracker.must_block.entry(object.id).or_default();
                        *tally = tally.saturating_add(1);
                    }
                }
            }
            Restriction::MustAttackPermanents {
                attackers,
                permanents,
            } => {
                let required = game
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&id| {
                        !game.is_phased_out(id)
                            && game
                                .object(id)
                                .is_some_and(|object| permanents.matches(object, &ctx, game))
                    })
                    .collect::<Vec<_>>();
                if required.is_empty() {
                    return;
                }
                for &object in &game.battlefield {
                    if !game.is_phased_out(object)
                        && let Some(object) = game.object(object)
                        && attackers.matches(object, &ctx, game)
                    {
                        tracker
                            .must_attack_permanents
                            .entry(object.id)
                            .or_default()
                            .extend(required.iter().copied());
                    }
                }
            }
            Restriction::MustBeBlockedBy { attacker, blockers } => {
                let matching = game.battlefield.iter().copied().filter(|&id| {
                    !game.is_phased_out(id) && game.object(id).is_some_and(|obj| blockers.matches(obj, &ctx, game))
                }).collect::<std::collections::HashSet<_>>();
                for &id in &game.battlefield {
                    if !game.is_phased_out(id) && game.object(id).is_some_and(|obj| attacker.matches(obj, &ctx, game)) {
                        tracker.must_be_blocked_by.entry(id).or_default().push(matching.clone());
                    }
                }
            }
            Restriction::MustBeBlocked(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.must_be_blocked.insert(obj_id);
                        let tally = tracker
                            .must_be_blocked_requirement_counts
                            .entry(obj_id)
                            .or_default();
                        *tally = tally.saturating_add(1);
                    }
                }
            }
            Restriction::MustBeBlockedByAtLeast { attacker, minimum } => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && attacker.matches(obj, &ctx, game)
                    {
                        tracker
                            .must_be_blocked_by_at_least
                            .entry(obj_id)
                            .or_default()
                            .push(*minimum);
                    }
                }
            }
            Restriction::BlockAlone(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_block_alone.insert(obj_id);
                    }
                }
            }
            Restriction::Untap(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_untap.insert(obj_id);
                    }
                }
            }
            Restriction::GainControl(objects, players) => {
                let forbidden = game.players.iter().filter(|player| players.matches_player(player.id, &ctx))
                    .map(|player| player.id).collect::<std::collections::HashSet<_>>();
                for &id in &game.battlefield {
                    if game.object(id).is_some_and(|object| objects.matches(object, &ctx, game)) {
                        tracker.cant_gain_control.entry(id).or_default().extend(forbidden.iter().copied());
                    }
                }
            }
            Restriction::BeAttachedBy(hosts, attachments) | Restriction::BeAttachedByNew(hosts, attachments) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && hosts.matches(obj, &ctx, game)
                    {
                        tracker.cant_be_attached_by.push(crate::game_state::CantBeAttachedBy {
                            only_new: matches!(self, Restriction::BeAttachedByNew(..)),
                            host: obj_id,
                            attachments: attachments.clone(),
                            controller,
                            source,
                        });
                    }
                }
            }
            Restriction::AttackBlockOrCrew(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_attack.insert(obj_id);
                        tracker.cant_block.insert(obj_id);
                        tracker.cant_crew.insert(obj_id);
                    }
                }
            }
            Restriction::BecomeUntapped(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_become_untapped.insert(obj_id);
                    }
                }
            }
            Restriction::BeBlocked(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_be_blocked.insert(obj_id);
                    }
                }
            }
            Restriction::BeDestroyed(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_be_destroyed.insert(obj_id);
                    }
                }
            }
            Restriction::BeRegenerated(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_be_regenerated.insert(obj_id);
                    }
                }
            }
            Restriction::BeSacrificedByCause { filter, cause } => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_be_sacrificed_by_cause.push((
                            obj_id,
                            cause.clone(),
                            controller,
                        ));
                    }
                }
            }
            Restriction::BeExiledByCause { filter, cause } => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_be_exiled_by_cause.push((
                            obj_id,
                            cause.clone(),
                            controller,
                        ));
                    }
                }
            }
            Restriction::EnterBattlefield(filter) => {
                let restriction = crate::game_state::CastRestrictionFilter {
                    source_number_owner: None,
                    filter: filter.clone(),
                    source,
                    controller: Some(controller),
                    iterated_player,
                    tagged_objects: tagged_objects.clone(),
                };
                if !tracker.cant_enter_battlefield.contains(&restriction) {
                    tracker.cant_enter_battlefield.push(restriction);
                }
            }
            Restriction::BecomeSuspected(filter) => {
                for &obj_id in &game.battlefield {
                    if !game.is_phased_out(obj_id)
                        && game
                            .object(obj_id)
                            .is_some_and(|object| filter.matches(object, &ctx, game))
                    {
                        tracker.cant_become_suspected.insert(obj_id);
                    }
                }
            }
            Restriction::BeSacrificed(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_be_sacrificed.insert(obj_id);
                    }
                }
            }
            Restriction::HaveCounterTypePlaced(filter, counter_type) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker
                            .cant_have_counter_types_placed
                            .insert((obj_id, *counter_type));
                    }
                }
            }
            Restriction::HaveCounterTypeRemoved(filter, counter_type) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker
                            .cant_have_counter_types_removed
                            .insert((obj_id, *counter_type));
                    }
                }
            }
            Restriction::HaveCountersPlaced(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_have_counters_placed.insert(obj_id);
                    }
                }
            }
            Restriction::BeTargeted(filter) => {
                for obj in game.objects_in_deterministic_order() {
                    let obj_id = obj.id;
                    if filter.matches(obj, &ctx, game) {
                        tracker.cant_be_targeted.insert(obj_id);
                    }
                }
            }
            Restriction::BeTargetedFrom(filter, source_filter) => {
                for obj in game.objects_in_deterministic_order() {
                    let obj_id = obj.id;
                    if filter.matches(obj, &ctx, game) {
                        tracker.cant_be_targeted_from.push(
                            crate::game_state::ObjectCantBeTargetedFrom {
                                object: obj_id,
                                source_filter: source_filter.clone(),
                                controller,
                            },
                        );
                    }
                }
            }
            Restriction::BeTargetedByRequirementsLimitedTo(filter, requirement_scope) => {
                for obj in game.objects_in_deterministic_order() {
                    let obj_id = obj.id;
                    if filter.matches(obj, &ctx, game) {
                        tracker.cant_be_targeted_by_limited_requirements.push(
                            crate::game_state::ObjectCantBeTargetedByLimitedRequirement {
                                object: obj_id,
                                requirement_scope: requirement_scope.clone(),
                                controller,
                            },
                        );
                    }
                }
            }
            Restriction::BeTargetedPlayer(filter) => {
                for player in &game.players {
                    if player.is_in_game() && player_matches_restriction_filter(player.id, filter) {
                        tracker.cant_target_players.insert(player.id);
                    }
                }
            }
            Restriction::BeTargetedPlayerFrom(player_filter, source_filter) => {
                // "You have protection from the chosen card type": the choice
                // is the restriction source's (CR 702.16a), not the targeting
                // spell's, so bind it now.
                let bound_filter = source.and_then(|source| {
                    crate::static_abilities::bind_chosen_filter_qualities(
                        source_filter,
                        game,
                        source,
                    )
                });
                let source_filter = bound_filter.as_ref().unwrap_or(source_filter);
                for player in &game.players {
                    if player.is_in_game()
                        && player_matches_restriction_filter(player.id, player_filter)
                    {
                        tracker.cant_target_players_from.push(
                            crate::game_state::PlayerCantBeTargetedFrom {
                                player: player.id,
                                source_filter: source_filter.clone(),
                                controller,
                            },
                        );
                    }
                }
            }
            Restriction::PlayerHexproofFrom(player_filter, source_filter) => {
                let bound_filter = source.and_then(|source| {
                    crate::static_abilities::bind_chosen_filter_qualities(
                        source_filter,
                        game,
                        source,
                    )
                });
                let source_filter = bound_filter.as_ref().unwrap_or(source_filter);
                for player in &game.players {
                    if player.is_in_game()
                        && player_matches_restriction_filter(player.id, player_filter)
                    {
                        tracker.player_hexproof_from.push(
                            crate::game_state::PlayerCantBeTargetedFrom {
                                player: player.id,
                                source_filter: source_filter.clone(),
                                controller,
                            },
                        );
                    }
                }
            }
            Restriction::BeCounteredFrom(filter, sources) => {
                for entry in &game.stack {
                    if !entry.is_ability && let Some(object) = game.object(entry.object_id)
                        && filter.matches(object, &ctx, game)
                    {
                        tracker.cant_be_countered_from.push((entry.object_id, sources.clone(), controller));
                    }
                }
            }
            Restriction::BeCountered(filter) => {
                for entry in &game.stack {
                    let obj_id = entry.object_id;
                    // "Abilities can't be countered" (Spider-Punk): an
                    // ability is its own stack object, evaluated through its
                    // entry and recorded under its stack identity so the
                    // spell it may share an object ID with stays unaffected.
                    if entry.is_ability {
                        let Some(ability_id) = entry.ability_id else {
                            continue;
                        };
                        let mut entry_ctx = ctx.clone();
                        entry_ctx.stack_entry = Some(ability_id);
                        if let Some(obj) = game.object(obj_id)
                            && filter.matches(obj, &entry_ctx, game)
                        {
                            tracker.cant_be_countered.insert(ability_id);
                        }
                        continue;
                    }
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_be_countered.insert(obj_id);
                    }
                }
            }
            Restriction::TurnFaceUp(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_turn_face_up.insert(obj_id);
                    }
                }
            }
            Restriction::Transform(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_transform.insert(obj_id);
                    }
                }
            }
            Restriction::PhaseOut(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_phase_out.insert(obj_id);
                    }
                }
            }
            Restriction::PhaseIn(filter) => {
                for &obj_id in &game.battlefield {
                    let Some(obj) = game.object(obj_id) else {
                        continue;
                    };
                    let matches = if game.is_phased_out(obj_id) {
                        let snapshot = ObjectSnapshot::from_object(obj, game);
                        filter.matches_snapshot(&snapshot, &ctx, game)
                    } else {
                        filter.matches(obj, &ctx, game)
                    };
                    if matches {
                        tracker.cant_phase_in.insert(obj_id);
                    }
                }
            }
            Restriction::AttackOrBlock(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_attack.insert(obj_id);
                        tracker.cant_block.insert(obj_id);
                    }
                }
            }
            Restriction::AttackOrBlockAlone(filter) => {
                for &obj_id in &game.battlefield {
                    if let Some(obj) = game.object(obj_id)
                        && filter.matches(obj, &ctx, game)
                    {
                        tracker.cant_attack_alone.insert(obj_id);
                        tracker.cant_block_alone.insert(obj_id);
                    }
                }
            }
        }
    }
}

/// A one-shot effect that occurs when a spell or ability resolves.
///
/// Effects are implemented via the `EffectExecutor` trait, allowing for modular
/// effect implementations with co-located tests. This struct wraps a trait object
/// that can execute any effect type.
///
/// Use the helper constructors (e.g., `Effect::draw()`, `Effect::damage()`) to
/// create effects rather than constructing directly.
pub struct Effect(
    pub Arc<dyn EffectExecutor>,
    Option<RetainedEffectModel>,
    Arc<TextChangeCache>,
    Option<Arc<crate::game_loop::target_plan::Instruction>>,
    // The right half of a fused spell begins a new target declaration scope.
    bool,
);

/// Immutable transformed executors are memoized by original executor and
/// directed word change. Repeated layer reads retain the same program-node
/// identities instead of manufacturing a new acquisition on each read.
struct TextChangeCache {
    executor: std::sync::Weak<dyn EffectExecutor>,
    values: std::sync::Mutex<
        std::collections::HashMap<
            ironsmith_core::TextChange,
            Result<Effect, crate::continuous::text_changes::TextChangeDomainError>,
        >,
    >,
    /// Directed changes whose source word provably has no occurrence in this
    /// executor's structural image (CR 612.2: nothing to change). Kept apart
    /// from `values`, which must not hold a clone of the owning effect.
    unaffected: std::sync::Mutex<Vec<ironsmith_core::TextChange>>,
}

/// The canonical executable model belongs to this exact immutable executor.
/// A direct replacement of the public executor must invalidate its model.
#[derive(Clone)]
struct RetainedEffectModel {
    executor: std::sync::Weak<dyn EffectExecutor>,
    json: Arc<str>,
}

impl std::fmt::Debug for Effect {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Preserve the runtime debug surface; transport metadata is not rules text.
        formatter.debug_tuple("Effect").field(&self.0).finish()
    }
}

impl Clone for Effect {
    fn clone(&self) -> Self {
        Effect(Arc::clone(&self.0), self.1.clone(), Arc::clone(&self.2), self.3.clone(), self.4)
    }
}

impl PartialEq for Effect {
    fn eq(&self, other: &Self) -> bool {
        // Cloned snapshots retain the same executor. Identity equality lets
        // transaction guards compare those snapshots without pretending that
        // independently constructed programs have structural equality.
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Effect {
    /// Select a reached native program through the same checked input and
    /// instruction-identity gateway as ordinary effect dispatch.
    pub(crate) fn select_prepared_action_program(
        &self,
        game: &mut GameState,
        ctx: &mut crate::effects::ExecutionContext,
    ) -> Result<Option<Box<dyn crate::effects::ActionProgramCursor>>, crate::effects::ExecutionError>
    {
        crate::effects::select_reached_action_program(game, self, ctx)
    }

    /// Prepare a simultaneous instruction with the same immutable result
    /// contract as ordinary execution, including nested result/tag wrappers.
    pub fn prepare_simultaneous_player_action(
        &self,
        game: &GameState,
        ctx: &mut crate::effects::ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, crate::effects::ExecutionError>
    {
        let inner = self.0.prepare_simultaneous_player_action(game, ctx)?;
        Ok(crate::effects::outcome_recording::record_proposal(
            inner,
            self.0.result_action(),
        ))
    }

    /// Record a cost owner's proposal through the same authored action gateway.
    /// Payment decorators retain their scopes while preparing payment children.
    pub fn prepare_simultaneous_payment(
        &self,
        game: &GameState,
        ctx: &mut crate::effects::ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, crate::effects::ExecutionError>
    {
        let cost = self.0.as_cost_executable().ok_or_else(|| {
            crate::effects::ExecutionError::Impossible("effect has no payment contract".into())
        })?;
        let inner = cost.prepare_simultaneous_payment(game, ctx)?;
        Ok(crate::effects::outcome_recording::record_proposal(
            inner,
            self.0.result_action(),
        ))
    }

    pub(crate) fn begin_fused_half(&mut self) {
        self.4 = true;
    }

    pub(crate) fn begins_fused_half(&self) -> bool {
        self.4
    }

    pub(crate) fn bind_targets(&mut self, binding: crate::game_loop::target_plan::Instruction) {
        self.3 = Some(Arc::new(binding));
    }

    pub(crate) fn target_instruction(&self) -> Option<&crate::game_loop::target_plan::Instruction> {
        let instruction = self.3.as_deref()?;
        self.2.executor.ptr_eq(&Arc::downgrade(&self.0)).then_some(instruction)
    }

    /// Walk executable operands, including untargeted scalar players.
    pub(crate) fn references_player(&self, player: &crate::PlayerFilter) -> bool {
        if self.0.directly_mentions_player_filter(player)
            || crate::effects::cards::scalar_mentions_player(self, player)
        {
            return true;
        }
        // A loop binds its own iterated player. References in the loop's
        // filter still belong to the outer context (checked above).
        if matches!(player, crate::PlayerFilter::IteratedPlayer)
            && (self.downcast_ref::<crate::effects::ForPlayersEffect>().is_some()
                || self.downcast_ref::<crate::effects::ForEachTaggedPlayerEffect>().is_some())
        {
            return false;
        }
        // A delayed ability binds its trigger's player when it fires.
        if let Some(delayed) = self.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>() {
            return delayed.controller.mentions_player_filter(player)
                || delayed.duration_player.as_ref().is_some_and(|p| p.mentions_player_filter(player));
        }
        let mut found = false;
        self.0.visit_resolution_child_effects(&mut |child| found = found || child.references_player(player));
        found
    }

    /// Create a new effect from an EffectExecutor implementation.
    pub fn new<E: EffectExecutor + 'static>(executor: E) -> Self {
        let executor: Arc<dyn EffectExecutor> = Arc::new(executor);
        let cache = TextChangeCache {
            executor: Arc::downgrade(&executor),
            values: std::sync::Mutex::new(std::collections::HashMap::new()),
            unaffected: std::sync::Mutex::new(Vec::new()),
        };
        Effect(executor, None, Arc::new(cache), None, false)
    }

    /// Rewrite this immutable definition through typed native owners. A
    /// caller that already captured this Effect keeps its old executor.
    pub fn with_text_change(
        &self,
        change: ironsmith_core::TextChange,
    ) -> Result<Self, crate::continuous::text_changes::TextChangeDomainError> {
        let valid_cache = self
            .2
            .executor
            .upgrade()
            .is_some_and(|executor| Arc::ptr_eq(&executor, &self.0));
        if valid_cache {
            if let Some(value) = self
                .2
                .values
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .get(&change)
                .cloned()
            {
                return value;
            }
            if self
                .2
                .unaffected
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .contains(&change)
            {
                return Ok(self.clone());
            }
        }
        let value =
            match crate::continuous::text_change_programs::rewrite_effect_words(self, change) {
                Ok(None) => return Ok(self.clone()),
                Ok(Some(value)) => Ok(value),
                // An executor outside the typed word domain is still within
                // the rules when its complete structural image cannot hold
                // the source word: the change has nothing to replace there.
                Err(_)
                    if !crate::continuous::text_changes::structural_image_may_hold_source_word(
                        &format!("{:?}", self.0),
                        change,
                    ) =>
                {
                    if valid_cache {
                        let mut unaffected = self
                            .2
                            .unaffected
                            .lock()
                            .unwrap_or_else(|poison| poison.into_inner());
                        if !unaffected.contains(&change) {
                            unaffected.push(change);
                        }
                    }
                    return Ok(self.clone());
                }
                Err(error) => Err(error),
            };
        if valid_cache {
            // Do not hold this lock during recursion through child programs.
            let mut cache = self
                .2
                .values
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            cache.entry(change).or_insert_with(|| value.clone()).clone()
        } else {
            value
        }
    }

    pub(crate) fn from_boxed_executor(executor: Box<dyn EffectExecutor>) -> Self {
        let executor: Arc<dyn EffectExecutor> = Arc::from(executor);
        let cache = TextChangeCache {
            executor: Arc::downgrade(&executor),
            values: std::sync::Mutex::new(std::collections::HashMap::new()),
            unaffected: std::sync::Mutex::new(Vec::new()),
        };
        Effect(executor, None, Arc::new(cache), None, false)
    }

    /// Retain the canonical model encoded by the compiler/artifact service.
    /// This is not a display string and must never be reparsed as Oracle text.
    /// The service owns validation and the versioned model vocabulary.
    pub fn with_serialized_model(mut self, json: impl Into<Arc<str>>) -> Self {
        self.1 = Some(RetainedEffectModel {
            executor: Arc::downgrade(&self.0),
            json: json.into(),
        });
        self
    }

    /// Return the retained model only while it describes this executor.
    /// Native callbacks without a model require an explicit codec boundary.
    pub fn serialized_model(&self) -> Option<&str> {
        let model = self.1.as_ref()?;
        let executor = model.executor.upgrade()?;
        if !Arc::ptr_eq(&executor, &self.0) {
            return None;
        }
        Some(&model.json)
    }

    /// Attempt to downcast this effect to a concrete executor type.
    pub fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        (self.0.as_ref() as &dyn std::any::Any).downcast_ref::<T>()
    }

    /// Structured production semantics, when the executor supports compact evaluation.
    pub fn mana_production(&self) -> Option<crate::mana_payment::program::ManaProduction<'_>> {
        self.0.mana_production()
    }

    /// Return mana symbols this effect can produce for inference call sites.
    pub fn producible_mana_symbols(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<Vec<ManaSymbol>> {
        self.0.producible_mana_symbols(game, source, controller)
    }

    /// Visit the direct child effects of this effect, if any.
    pub fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        self.0.visit_child_effects(visitor);
    }

    /// Visit definitions owned by this immutable executor, preserving native
    /// ability occurrence identities that canonical models cannot reconstruct.
    pub fn visit_card_definitions(&self, visitor: &mut dyn FnMut(&crate::cards::CardDefinition)) {
        self.0.visit_card_definitions(visitor);
    }

    /// Return a transparent wrapper's inner effect, if this effect has one.
    pub fn transparent_child_effect(&self) -> Option<&Effect> {
        self.0.transparent_child_effect()
    }

    /// Return target-selection metadata for this effect, if it declares a target.
    pub fn target_selection_profile(&self) -> Option<crate::effects::TargetSelectionProfile<'_>> {
        self.0.target_selection_profile()
    }

    /// Return modal child-effect metadata for target-selection planning.
    pub fn modal_effect_spec(&self) -> Option<crate::effects::ModalEffectSpec<'_>> {
        self.0.modal_effect_spec()
    }

    /// Return the casting-time modal specification after evaluating wrappers
    /// whose active branch depends on the current game state.
    pub fn modal_spec_with_context(
        &self,
        game: &GameState,
        controller: PlayerId,
        source: ObjectId,
    ) -> Option<crate::effects::ModalSpec> {
        self.0.get_modal_spec_with_context(game, controller, source)
    }

    /// Return true when this effect only prepares resolution context.
    pub fn is_resolution_prelude(&self) -> bool {
        self.0.as_resolution_prelude().is_some()
    }

    /// Return true when this effect can consume X as a cost.
    pub fn references_cost_x(&self) -> bool {
        self.0.references_cost_x()
    }

    /// Maximum legal X value for this effect when used as a cost.
    pub fn max_cost_x(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<u32> {
        self.0.max_cost_x(game, source, controller)
    }

    /// Return true when this effect subtree structurally contains mana production.
    pub fn contains_mana_production(&self) -> bool {
        self.0.contains_mana_production()
    }

    /// Return true when this effect subtree can add mana in the given context.
    pub fn could_produce_mana(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> bool {
        self.0.could_produce_mana(game, source, controller)
    }

    /// Collect all inferable mana symbols from this effect subtree.
    pub fn collect_producible_mana_symbols(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        out: &mut Vec<ManaSymbol>,
    ) {
        self.0
            .collect_producible_mana_symbols(game, source, controller, out);
    }

    /// Return the primary runtime execution category for this effect.
    pub fn primary_execution_category(&self) -> EffectExecutionCategory {
        self.0.primary_execution_category()
    }

    /// Return all runtime execution categories this effect participates in.
    pub fn execution_categories(&self) -> Vec<EffectExecutionCategory> {
        self.0.execution_categories()
    }

    /// Tag this effect's target for reference by subsequent effects.
    ///
    /// This wraps the effect in a `TaggedEffect` that captures a snapshot of
    /// the first object target before executing the inner effect. Subsequent
    /// effects can then reference this object using:
    /// - `PlayerFilter::ControllerOf(ObjectRef::tagged("tag_name"))`
    /// - `PlayerFilter::OwnerOf(ObjectRef::tagged("tag_name"))`
    ///
    /// # Example
    ///
    /// ```ignore
    /// // "Destroy target permanent. Its controller creates a 3/3 token."
    /// vec![
    ///     Effect::destroy(ChooseSpec::permanent()).tag("destroyed"),
    ///     Effect::create_tokens_player(
    ///         elephant_token(),
    ///         1,
    ///         PlayerFilter::ControllerOf(ObjectRef::tagged("destroyed")),
    ///     ),
    /// ]
    /// ```
    pub fn tag(self, tag: impl Into<TagKey>) -> Self {
        use crate::effects::TaggedEffect;
        Self::new(TaggedEffect::new(tag.into(), self))
    }

    /// Wrap this effect to tag ALL object targets for later reference by subsequent effects.
    ///
    /// Unlike `tag()` which only tags the first target, this method tags all object
    /// targets. This is useful for effects like "destroy all creatures" where
    /// subsequent effects need to reference all the destroyed creatures.
    ///
    /// # Example
    ///
    /// ```ignore
    /// // "Destroy all creatures. Their controllers each create a 3/3 for each
    /// // creature they controlled that was destroyed this way."
    /// vec![
    ///     Effect::destroy_all(ObjectFilter::creature()).tag_all("destroyed"),
    ///     Effect::for_each_controller_of_tagged("destroyed", vec![
    ///         Effect::create_tokens_player(
    ///             elephant_token(),
    ///             Value::TaggedCount,
    ///             PlayerFilter::IteratedPlayer,
    ///         ),
    ///     ]),
    /// ]
    /// ```
    pub fn tag_all(self, tag: impl Into<TagKey>) -> Self {
        use crate::effects::TagAllEffect;
        Self::new(TagAllEffect::new(tag.into(), self))
    }

    /// Tag the triggering object for later reference by subsequent effects.
    ///
    /// This is used for triggered abilities that refer to "that creature/permanent".
    pub fn tag_triggering_object(tag: impl Into<TagKey>) -> Self {
        use crate::effects::TagTriggeringObjectEffect;
        Self::new(TagTriggeringObjectEffect::new(tag.into()))
    }

    /// Tag the source of the triggering event for later reference.
    pub fn tag_triggering_source(tag: impl Into<TagKey>) -> Self {
        use crate::effects::TagTriggeringSourceEffect;
        Self::new(TagTriggeringSourceEffect::new(tag.into()))
    }

    /// Tag blockers from the triggering block event for later reference.
    pub fn tag_triggering_blockers(tag: impl Into<TagKey>, filter: Option<ObjectFilter>) -> Self {
        use crate::effects::TagTriggeringBlockersEffect;
        Self::new(TagTriggeringBlockersEffect::new(tag.into(), filter))
    }

    /// Tag the attacking creature from the triggering block event.
    pub fn tag_triggering_attacker(tag: impl Into<TagKey>, filter: Option<ObjectFilter>) -> Self {
        use crate::effects::TagTriggeringAttackerEffect;
        Self::new(TagTriggeringAttackerEffect::new(tag.into(), filter))
    }

    /// Tag whichever participant in a block event is not this ability's source.
    pub fn tag_other_block_participant(
        tag: impl Into<TagKey>,
        filter: Option<ObjectFilter>,
    ) -> Self {
        use crate::effects::TagOtherBlockParticipantEffect;
        Self::new(TagOtherBlockParticipantEffect::new(tag.into(), filter))
    }

    /// Tag the participant opposite a filter-selected combat subject.
    pub fn tag_other_block_participant_matching_subject(
        tag: impl Into<TagKey>,
        subject_filter: ObjectFilter,
        other_filter: ObjectFilter,
    ) -> Self {
        use crate::effects::TagOtherBlockParticipantEffect;
        Self::new(TagOtherBlockParticipantEffect::matching_subject(
            tag.into(),
            subject_filter,
            other_filter,
        ))
    }

    /// Tag the damaged object from the triggering damage event.
    pub fn tag_triggering_damage_target(tag: impl Into<TagKey>) -> Self {
        use crate::effects::TagTriggeringDamageTargetEffect;
        Self::new(TagTriggeringDamageTargetEffect::new(tag.into()))
    }

    /// Tag the object attached to the source (equipment/aura) for later reference.
    pub fn tag_attached_to_source(tag: impl Into<TagKey>) -> Self {
        use crate::effects::TagAttachedToSourceEffect;
        Self::new(TagAttachedToSourceEffect::new(tag.into()))
    }

    /// Create a "can't" restriction effect with a specific duration.
    pub fn cant_until(restriction: Restriction, duration: Until) -> Self {
        use crate::effects::CantEffect;
        Self::new(CantEffect::new(restriction, duration))
    }

    pub fn cant_starting(
        restriction: Restriction,
        duration: Until,
        start: crate::effect::RestrictionStart,
    ) -> Self {
        use crate::effects::CantEffect;
        Self::new(CantEffect::starting(restriction, duration, start))
    }
}

/// A mode for modal spells.
pub type EffectMode = ironsmith_core::EffectMode<Effect>;

/// Description for creating an emblem.
#[derive(Debug, Clone)]
pub struct EmblemDescription {
    pub name: String,
    pub text: String,
    /// Abilities granted by this emblem.
    pub abilities: Vec<crate::ability::Ability>,
}

impl EmblemDescription {
    /// Create a new emblem description.
    pub fn new(name: &str, text: &str) -> Self {
        Self {
            name: name.to_string(),
            text: text.to_string(),
            abilities: Vec::new(),
        }
    }

    /// Add an ability to the emblem.
    pub fn with_ability(mut self, ability: crate::ability::Ability) -> Self {
        self.abilities.push(ability);
        self
    }
}

// === Builder methods for common effects ===

impl Effect {
    /// Create a "deal N damage to target" effect.
    pub fn deal_damage(amount: impl Into<Value>, target: ChooseSpec) -> Self {
        use crate::effects::DealDamageEffect;
        Self::new(DealDamageEffect::new(amount, target))
    }

    /// Create a "draw N cards" effect.
    pub fn draw(count: impl Into<Value>) -> Self {
        use crate::effects::DrawCardsEffect;
        Self::new(DrawCardsEffect::you(count))
    }

    pub fn note_life_total() -> Self {
        use crate::effects::NoteLifeTotalEffect;
        Self::new(NoteLifeTotalEffect)
    }

    /// Create a "target player draws N cards" effect.
    pub fn target_draws(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::DrawCardsEffect;
        Self::new(DrawCardsEffect::new(count, player))
    }

    /// Create a "target creature connives" effect.
    pub fn connive(target: ChooseSpec) -> Self {
        use crate::effects::ConniveEffect;
        Self::new(ConniveEffect::new(target))
    }

    /// Create a "target creature connives N" effect.
    pub fn connive_with_count(target: ChooseSpec, count: impl Into<Value>) -> Self {
        use crate::effects::ConniveEffect;
        Self::new(ConniveEffect::new_with_count(target, count))
    }

    /// Create a "goad target creature" effect.
    pub fn goad(target: ChooseSpec) -> Self {
        use crate::effects::GoadEffect;
        Self::new(GoadEffect::new(target))
    }

    /// Create a goad effect with an explicit duration.
    pub fn goad_for(target: ChooseSpec, duration: Until) -> Self {
        use crate::effects::GoadEffect;
        Self::new(GoadEffect::with_duration(target, duration))
    }

    /// Goad whose printed text spells the requirement out (Kardur, Doomscourge).
    pub fn goad_requirement_for(target: ChooseSpec, duration: Until) -> Self {
        use crate::effects::GoadEffect;
        Self::new(GoadEffect::with_duration(target, duration).spelled_out_requirement())
    }

    /// Create a "detain target permanent" effect.
    pub fn detain(target: ChooseSpec) -> Self {
        use crate::effects::DetainEffect;
        Self::new(DetainEffect::new(target))
    }

    /// Create a "that permanent becomes prepared" effect.
    pub fn prepare(target: ChooseSpec) -> Self {
        use crate::effects::PrepareEffect;
        Self::new(PrepareEffect::new(target))
    }

    /// Create a "suspect target creature" effect.
    pub fn suspect(target: ChooseSpec) -> Self {
        use crate::effects::SuspectEffect;
        Self::new(SuspectEffect::new(target))
    }

    /// Create a "target creature is no longer suspected" effect.
    pub fn clear_suspected(target: ChooseSpec) -> Self {
        use crate::effects::ClearSuspectedEffect;
        Self::new(ClearSuspectedEffect::new(target))
    }

    /// Create an "all suspected creatures are no longer suspected" effect.
    pub fn clear_all_suspected() -> Self {
        use crate::effects::ClearSuspectedEffect;
        Self::new(ClearSuspectedEffect::all())
    }

    /// Create an "explore" effect for a chosen object.
    pub fn clear_goad(target: ChooseSpec) -> Self {
        use crate::effects::ClearGoadEffect;
        Self::new(ClearGoadEffect::new(target))
    }

    /// Create an "all suspected creatures are no longer suspected" effect.
    pub fn clear_all_goad() -> Self {
        use crate::effects::ClearGoadEffect;
        Self::new(ClearGoadEffect::all())
    }

    /// Create an "explore" effect for a chosen object.
    pub fn explore(target: ChooseSpec) -> Self {
        use crate::effects::ExploreEffect;
        Self::new(ExploreEffect::new(target))
    }

    /// Create an "open an Attraction" effect.
    pub fn open_attraction() -> Self {
        use crate::effects::OpenAttractionEffect;
        Self::new(OpenAttractionEffect::new())
    }

    /// Create a "put a sticker on" effect.
    pub fn put_sticker(target: ChooseSpec, action: crate::events::KeywordActionKind) -> Self {
        use crate::effects::PutStickerEffect;
        Self::new(PutStickerEffect::new(target, action))
    }

    pub fn unlock_room_door(
        player: crate::target::PlayerFilter,
        room_filter: crate::target::ObjectFilter,
    ) -> Self {
        Self::new(crate::effects::UnlockRoomDoorEffect::new(
            player,
            room_filter,
        ))
    }

    /// Create a "manifest dread" effect.
    pub fn manifest_dread() -> Self {
        use crate::effects::ManifestDreadEffect;
        Self::new(ManifestDreadEffect::new())
    }

    /// Create a "manifest the top card of [library]" effect.
    pub fn manifest_top_card_of_library(player: crate::filter::PlayerFilter) -> Self {
        use crate::effects::ManifestTopCardOfLibraryEffect;
        Self::new(ManifestTopCardOfLibraryEffect::new(player))
    }

    /// Create a "cloak the top card of [library]" effect.
    pub fn cloak_top_card_of_library(player: crate::filter::PlayerFilter) -> Self {
        use crate::effects::ManifestTopCardOfLibraryEffect;
        Self::new(ManifestTopCardOfLibraryEffect::cloak(player))
    }

    /// Create a "manifest a card from your hand" effect.
    pub fn manifest_card_from_hand() -> Self {
        use crate::effects::ManifestCardFromHandEffect;
        Self::new(ManifestCardFromHandEffect::new())
    }

    /// Create a "populate" effect.
    pub fn populate(count: impl Into<Value>) -> Self {
        use crate::effects::PopulateEffect;
        Self::new(PopulateEffect::new(count))
    }

    /// Create a "behold" effect.
    pub fn behold(subtype: crate::types::Subtype, count: u32) -> Self {
        use crate::effects::BeholdEffect;
        Self::new(BeholdEffect::you(subtype, count))
    }

    /// Create a "bolster N" effect.
    pub fn bolster_value(amount: Value) -> Self {
        Self::new(crate::effects::BolsterEffect::with_value(amount))
    }

    pub fn bolster(amount: u32) -> Self {
        use crate::effects::BolsterEffect;
        Self::new(BolsterEffect::new(amount))
    }

    /// Create a "devour N" effect.
    pub fn devour(multiplier: u32) -> Self {
        use crate::effects::DevourEffect;
        Self::new(DevourEffect::new(multiplier))
    }

    /// Create an "amplify N" effect.
    pub fn amplify(amount: u32) -> Self {
        use crate::effects::AmplifyEffect;
        Self::new(AmplifyEffect::new(amount))
    }

    /// Create a "backup N" effect.
    pub fn backup(amount: u32, granted_abilities: Vec<crate::ability::Ability>) -> Self {
        use crate::effects::BackupEffect;
        Self::new(BackupEffect::new(amount, granted_abilities))
    }

    /// Create a "support N" effect.
    pub fn support(amount: u32) -> Self {
        use crate::effects::SupportEffect;
        Self::new(SupportEffect::new(amount))
    }

    /// Create an "adapt N" effect.
    pub fn adapt(amount: u32) -> Self {
        use crate::effects::AdaptEffect;
        Self::new(AdaptEffect::new(amount))
    }

    /// Create an "amass" effect.
    pub fn amass(subtype: Option<crate::types::Subtype>, amount: impl Into<Value>) -> Self {
        use crate::effects::AmassEffect;
        Self::new(AmassEffect::new(subtype, amount))
    }

    /// Create a "venture into the dungeon" effect for a specific player.
    pub fn venture_into_dungeon_player(player: PlayerFilter) -> Self {
        use crate::effects::VentureIntoDungeonEffect;
        Self::new(VentureIntoDungeonEffect::new(player))
    }

    /// Create a venture effect that starts in Undercity when the player has no active dungeon.
    pub fn venture_into_undercity_player(player: PlayerFilter) -> Self {
        use crate::effects::VentureIntoDungeonEffect;
        Self::new(VentureIntoDungeonEffect::via_initiative(player))
    }

    /// Create a "take the initiative" effect for a specific player.
    pub fn take_initiative_player(player: PlayerFilter) -> Self {
        use crate::effects::TakeInitiativeEffect;
        Self::new(TakeInitiativeEffect::new(player))
    }

    /// Emit a keyword-action event (for "when you <keyword action>" triggers).
    pub fn emit_keyword_action(action: crate::events::KeywordActionKind, amount: u32) -> Self {
        use crate::effects::EmitKeywordActionEffect;
        Self::new(EmitKeywordActionEffect::new(action, amount))
    }

    /// Emit a Gift-given event (for "when a player gives a gift" triggers).
    pub fn emit_gift_given(recipient: PlayerFilter) -> Self {
        use crate::effects::EmitGiftGivenEffect;
        Self::new(EmitGiftGivenEffect::new(recipient))
    }

    /// Create a "counter target activated or triggered ability" effect.
    pub fn counter_activated_or_triggered_ability() -> Self {
        use crate::effects::CounterAbilityEffect;
        Self::new(CounterAbilityEffect::new())
    }

    /// Create a "gain N life" effect.
    pub fn gain_life(amount: impl Into<Value>) -> Self {
        use crate::effects::GainLifeEffect;
        Self::new(GainLifeEffect::you(amount))
    }

    /// Create a "gain N life" effect for a specific player.
    pub fn gain_life_player(amount: impl Into<Value>, player: ChooseSpec) -> Self {
        use crate::effects::GainLifeEffect;
        Self::new(GainLifeEffect::new(amount, player))
    }

    /// Create a "target player gains N life" effect.
    pub fn gain_life_target(amount: impl Into<Value>) -> Self {
        use crate::effects::GainLifeEffect;
        Self::new(GainLifeEffect::target_player(amount))
    }

    /// Create a "lose N life" effect.
    pub fn lose_life(amount: impl Into<Value>) -> Self {
        use crate::effects::LoseLifeEffect;
        Self::new(LoseLifeEffect::you(amount))
    }

    /// Create a "lose N life" effect for a specific player.
    pub fn lose_life_player(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::LoseLifeEffect;
        Self::new(LoseLifeEffect::with_filter(amount, player))
    }

    /// Create a fixed life-payment effect.
    pub fn pay_life(amount: impl Into<Value>) -> Self {
        use crate::effects::PayLifeEffect;
        Self::new(PayLifeEffect::you(amount))
    }

    /// Create a fixed life-payment effect for a specific player.
    pub fn pay_life_player(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::PayLifeEffect;
        Self::new(PayLifeEffect::with_filter(amount, player))
    }

    /// Create a "target player loses N life" effect.
    pub fn lose_life_target(amount: impl Into<Value>) -> Self {
        use crate::effects::LoseLifeEffect;
        Self::new(LoseLifeEffect::target_player(amount))
    }

    /// Create a "set life total to N" effect.
    pub fn set_life_total(amount: impl Into<Value>) -> Self {
        use crate::effects::SetLifeTotalEffect;
        Self::new(SetLifeTotalEffect::you(amount))
    }

    /// Create a "set life total to N" effect for a specific player.
    pub fn set_life_total_player(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::SetLifeTotalEffect;
        Self::new(SetLifeTotalEffect::new(amount, player))
    }

    /// Create an "increase speed by N" effect.
    pub fn increase_speed(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::IncreaseSpeedEffect;
        Self::new(IncreaseSpeedEffect::new(amount, player))
    }

    /// Create a "reduce speed by N" effect.
    pub fn reduce_speed(amount: impl Into<Value>, player: PlayerFilter, minimum: u8) -> Self {
        use crate::effects::ReduceSpeedEffect;
        Self::new(ReduceSpeedEffect::new(amount, player, minimum))
    }

    /// Create an effect that doubles each type of unspent mana a player has.
    pub fn double_mana_pool_player(player: PlayerFilter) -> Self {
        use crate::effects::DoubleManaPoolEffect;
        Self::new(DoubleManaPoolEffect::new(player))
    }

    /// "<player> activates a mana ability of each land they control".
    pub fn activate_mana_ability_of_each_land_player(player: PlayerFilter) -> Self {
        Self::new(crate::effects::ActivateManaAbilityOfEachLandEffect::new(player))
    }

    /// Create an effect that empties all unspent mana from a player's mana pool.
    pub fn empty_mana_pool_player(player: PlayerFilter) -> Self {
        use crate::effects::EmptyManaPoolEffect;
        Self::new(EmptyManaPoolEffect::new(player))
    }

    /// Create a "become the monarch" effect for the controller.
    pub fn become_monarch() -> Self {
        use crate::effects::BecomeMonarchEffect;
        Self::new(BecomeMonarchEffect::you())
    }

    /// Create a "become the monarch" effect for a specific player.
    pub fn become_monarch_player(player: PlayerFilter) -> Self {
        use crate::effects::BecomeMonarchEffect;
        Self::new(BecomeMonarchEffect::new(player))
    }

    /// Create a "The Ring tempts you" effect for the controller.
    pub fn ring_tempts_you() -> Self {
        use crate::effects::RingTemptsYouEffect;
        Self::new(RingTemptsYouEffect::you())
    }

    /// Create a "The Ring tempts you" effect for a specific player.
    pub fn ring_tempts_player(player: PlayerFilter) -> Self {
        use crate::effects::RingTemptsYouEffect;
        Self::new(RingTemptsYouEffect::new(player))
    }

    /// Create an "exchange life totals" effect.
    pub fn exchange_life_totals(player1: PlayerFilter, player2: PlayerFilter) -> Self {
        use crate::effects::ExchangeLifeTotalsEffect;
        Self::new(ExchangeLifeTotalsEffect::new(player1, player2))
    }

    /// Create an "exchange text boxes" effect.
    pub fn exchange_text_boxes(target: ChooseSpec) -> Self {
        use crate::effects::ExchangeTextBoxesEffect;
        Self::new(ExchangeTextBoxesEffect::new(target))
    }

    /// Create an "exchange zone contents" effect.
    pub fn exchange_zones(
        player: PlayerFilter,
        zone1: crate::zone::Zone,
        zone2: crate::zone::Zone,
    ) -> Self {
        use crate::effects::ExchangeZonesEffect;
        Self::new(ExchangeZonesEffect::new(player, zone1, zone2))
    }

    /// Create an "aura swap" effect.
    pub fn aura_swap() -> Self {
        use crate::effects::AuraSwapEffect;
        Self::new(AuraSwapEffect::new())
    }

    /// Create an "exchange values" effect.
    pub fn exchange_values(
        left: crate::effects::ExchangeValueOperand,
        right: crate::effects::ExchangeValueOperand,
        duration: Until,
    ) -> Self {
        use crate::effects::ExchangeValuesEffect;
        Self::new(ExchangeValuesEffect::new(left, right, duration))
    }

    /// Create a "destroy target permanent" effect.
    pub fn destroy(choice: ChooseSpec) -> Self {
        use crate::effects::DestroyEffect;
        Self::new(DestroyEffect::target(choice))
    }

    /// Create an "exile target" effect.
    pub fn exile(choice: ChooseSpec) -> Self {
        use crate::effects::ExileEffect;
        Self::new(ExileEffect::target(choice))
    }

    /// Create a haunt exile effect: exiles the source and schedules a delayed
    /// trigger with the given effects/choices for when the haunted creature dies.
    pub fn haunt_exile(haunt_effects: Vec<Self>, haunt_choices: Vec<ChooseSpec>) -> Self {
        use crate::effects::HauntExileEffect;
        Self::new(HauntExileEffect::new(haunt_effects, haunt_choices))
    }

    /// Create an "exile any number of targets" effect.
    pub fn exile_any_number(choice: ChooseSpec) -> Self {
        use crate::effects::ExileEffect;
        Self::new(ExileEffect::any_number(choice))
    }

    /// Create an "exile target until this source leaves the battlefield" effect.
    pub fn exile_until_source_leaves(choice: ChooseSpec) -> Self {
        use crate::effects::ExileUntilEffect;
        Self::new(ExileUntilEffect::source_leaves(choice))
    }

    /// Create an "exile ... until <duration>" effect.
    pub fn exile_until(choice: ChooseSpec, duration: crate::effects::ExileUntilDuration) -> Self {
        use crate::effects::ExileUntilEffect;
        Self::new(ExileUntilEffect::new(choice, duration))
    }

    /// Create a "sacrifice" effect.
    pub fn sacrifice(filter: ObjectFilter, count: impl Into<Value>) -> Self {
        use crate::effects::SacrificeEffect;
        Self::new(SacrificeEffect::you(filter, count))
    }

    /// Create a "sacrifice" effect for a specific player.
    pub fn sacrifice_player(
        filter: ObjectFilter,
        count: impl Into<Value>,
        player: PlayerFilter,
    ) -> Self {
        use crate::effects::SacrificeEffect;
        Self::new(SacrificeEffect::player(filter, count, player))
    }

    /// Create a "sacrifice source" effect (self-sacrifice).
    pub fn sacrifice_source() -> Self {
        use crate::effects::SacrificeTargetEffect;
        Self::new(SacrificeTargetEffect::source())
    }

    /// Create a "discard this card" cost effect.
    pub fn discard_source_as_cost() -> Self {
        use crate::effects::DiscardEffect;
        Self::new(DiscardEffect::new_with_filter(
            1,
            PlayerFilter::You,
            false,
            Some(ObjectFilter::source().in_zone(Zone::Hand)),
        ))
    }

    /// Create a "return target card to its owner's hand" effect.
    pub fn return_to_hand(objects: ObjectFilter) -> Self {
        use crate::effects::ReturnToHandEffect;
        Self::new(ReturnToHandEffect::target(ChooseSpec::Object(objects)))
    }

    /// Create a "return the source permanent to its owner's hand" cost effect.
    pub fn return_source_to_hand_as_cost() -> Self {
        use crate::effects::ReturnToHandEffect;
        Self::new(ReturnToHandEffect::with_spec(ChooseSpec::Source))
    }

    /// Create a "destroy all permanents matching filter" effect.
    pub fn destroy_all(filter: ObjectFilter) -> Self {
        use crate::effects::DestroyEffect;
        Self::new(DestroyEffect::all(filter))
    }

    /// Create an "exile all permanents matching filter" effect.
    pub fn exile_all(filter: ObjectFilter) -> Self {
        use crate::effects::ExileEffect;
        Self::new(ExileEffect::all(filter))
    }

    /// Create a "return all permanents matching filter to owners' hands" effect.
    pub fn return_all_to_hand(filter: ObjectFilter) -> Self {
        use crate::effects::ReturnToHandEffect;
        Self::new(ReturnToHandEffect::all(filter))
    }

    /// Create an "each player sacrifices permanents matching filter" effect.
    pub fn each_player_sacrifices(filter: ObjectFilter, count: impl Into<Value>) -> Self {
        use crate::effects::EachPlayerSacrificesEffect;
        Self::new(EachPlayerSacrificesEffect::new(
            filter,
            count.into(),
            PlayerFilter::Any,
        ))
    }

    /// Create a "move target to zone" effect.
    pub fn move_to_zone(target: ChooseSpec, zone: Zone, to_top: bool) -> Self {
        use crate::effects::MoveToZoneEffect;
        Self::new(MoveToZoneEffect::new(target, zone, to_top))
    }

    pub fn move_to_library_top_or_bottom_choice(target: ChooseSpec) -> Self {
        use crate::effects::MoveToLibraryTopOrBottomChoiceEffect;
        Self::new(MoveToLibraryTopOrBottomChoiceEffect::new(target))
    }

    /// Create an effect that shuffles specific objects into a library and
    /// still shuffles that library even if none of those objects move.
    pub fn shuffle_objects_into_library(target: ChooseSpec, player: PlayerFilter) -> Self {
        use crate::effects::ShuffleObjectsIntoLibraryEffect;
        Self::new(ShuffleObjectsIntoLibraryEffect::new(target, player))
    }

    pub fn may_move_to_zone(target: ChooseSpec, zone: Zone, decider: PlayerFilter) -> Self {
        use crate::effects::MayMoveToZoneEffect;
        Self::new(MayMoveToZoneEffect::new(target, zone, decider))
    }

    /// Create a "return target card from graveyard to hand" effect.
    pub fn return_from_graveyard_to_hand(target: ChooseSpec) -> Self {
        Self::return_from_graveyard_to_hand_with_random(target, false)
    }

    /// Create a "return target card from graveyard to hand" effect with optional random selection wording.
    pub fn return_from_graveyard_to_hand_with_random(target: ChooseSpec, random: bool) -> Self {
        use crate::effects::ReturnFromGraveyardToHandEffect;
        Self::new(ReturnFromGraveyardToHandEffect::new(target, random))
    }

    /// Create a "return target card from graveyard to battlefield" effect.
    pub fn return_from_graveyard_to_battlefield(target: ChooseSpec, tapped: bool) -> Self {
        Self::new(crate::effects::MoveToZoneEffect::return_from_graveyard(target, tapped))
    }

    /// Create a "return this card from graveyard or exile to battlefield" effect.
    ///
    /// This effect uses the triggering event's snapshot to locate the card.
    pub fn return_from_graveyard_or_exile_to_battlefield(tapped: bool) -> Self {
        use crate::effects::ReturnFromGraveyardOrExileToBattlefieldEffect;
        Self::new(ReturnFromGraveyardOrExileToBattlefieldEffect::new(tapped))
    }

    /// Create a "put onto battlefield" effect.
    pub fn put_onto_battlefield(
        target: ChooseSpec,
        tapped: bool,
        controller: PlayerFilter,
    ) -> Self {
        use crate::effects::PutOntoBattlefieldEffect;
        Self::new(PutOntoBattlefieldEffect::new(target, tapped, controller))
    }

    /// Create a "counter target spell" effect.
    pub fn counter(target: ChooseSpec) -> Self {
        use crate::effects::CounterEffect;
        Self::new(CounterEffect::new(target))
    }

    /// Create a "counter unless pays" effect.
    pub fn counter_unless_pays(target: ChooseSpec, mana: Vec<ManaSymbol>) -> Self {
        Self::counter_unless_pays_with_life(target, mana, None)
    }

    /// Create a "counter unless pays [total cost]" effect.
    pub fn counter_unless_pays_total_cost(
        target: ChooseSpec,
        cost: crate::cost::TotalCost,
    ) -> Self {
        let player = match target.base() {
            ChooseSpec::SpecificObject(id) => PlayerFilter::ControllerOf(ObjectRef::Specific(*id)),
            ChooseSpec::Tagged(tag) => PlayerFilter::ControllerOf(ObjectRef::Tagged(tag.clone())),
            _ => PlayerFilter::ControllerOf(ObjectRef::Target),
        };
        Self::unless_pays_total_cost(vec![Self::counter(target)], player, cost)
    }

    /// Create a "counter unless pays [mana] and [life]" effect.
    pub fn counter_unless_pays_with_life(
        target: ChooseSpec,
        mana: Vec<ManaSymbol>,
        life: Option<Value>,
    ) -> Self {
        Self::counter_unless_pays_with_life_and_additional_and_x(target, mana, life, None, None)
    }

    /// Create a "counter unless pays [mana] and optional dynamic additional generic mana" effect.
    pub fn counter_unless_pays_with_life_and_additional(
        target: ChooseSpec,
        mana: Vec<ManaSymbol>,
        life: Option<Value>,
        additional_generic: Option<Value>,
    ) -> Self {
        Self::counter_unless_pays_with_life_and_additional_and_x(
            target,
            mana,
            life,
            additional_generic,
            None,
        )
    }

    /// Create a "counter unless pays [mana]" effect with optional life, dynamic additional
    /// generic mana, and a bound X value.
    pub fn counter_unless_pays_with_life_and_additional_and_x(
        target: ChooseSpec,
        mana: Vec<ManaSymbol>,
        life: Option<Value>,
        additional_generic: Option<Value>,
        x_value: Option<Value>,
    ) -> Self {
        let player = match target.base() {
            ChooseSpec::SpecificObject(id) => PlayerFilter::ControllerOf(ObjectRef::Specific(*id)),
            ChooseSpec::Tagged(tag) => PlayerFilter::ControllerOf(ObjectRef::Tagged(tag.clone())),
            _ => PlayerFilter::ControllerOf(ObjectRef::Target),
        };
        Self::unless_pays_with_life_and_additional_and_x(
            vec![Self::counter(target)],
            player,
            mana,
            life,
            additional_generic,
            x_value,
        )
    }

    /// Create a "copy target spell" effect.
    pub fn copy_spell(target: ChooseSpec) -> Self {
        use crate::effects::CopySpellEffect;
        Self::new(CopySpellEffect::single(target))
    }

    /// Create a "copy target spell N times" effect.
    pub fn copy_spell_n(target: ChooseSpec, count: impl Into<Value>) -> Self {
        use crate::effects::CopySpellEffect;
        Self::new(CopySpellEffect::new(target, count))
    }

    /// Create a "choose new targets" effect for objects from a prior effect result.
    pub fn choose_new_targets(from_effect: EffectId) -> Self {
        use crate::effects::ChooseNewTargetsEffect;
        Self::new(ChooseNewTargetsEffect::must(from_effect))
    }

    /// Create a "you may choose new targets" effect for objects from a prior effect result.
    pub fn may_choose_new_targets(from_effect: EffectId) -> Self {
        use crate::effects::ChooseNewTargetsEffect;
        Self::new(ChooseNewTargetsEffect::may(from_effect))
    }

    /// Create a "[player] may choose new targets" effect.
    pub fn may_choose_new_targets_player(from_effect: EffectId, chooser: PlayerFilter) -> Self {
        use crate::effects::ChooseNewTargetsEffect;
        Self::new(ChooseNewTargetsEffect::may_for_player(from_effect, chooser))
    }

    /// Create an effect that scales the X value of a spell or ability on the stack.
    pub fn scale_x_value(target: ChooseSpec, multiplier: u32) -> Self {
        Self::new(crate::effects::ScaleXValueEffect::new(target, multiplier))
    }

    /// Create an effect that sets the X value of a spell or ability on the
    /// stack ("have the value of X become 5").
    pub fn set_x_value(target: ChooseSpec, value: u32) -> Self {
        Self::new(crate::effects::ScaleXValueEffect::set_to(target, value))
    }

    /// Create a "create N tokens" effect.
    pub fn create_tokens(token: crate::cards::CardDefinition, count: impl Into<Value>) -> Self {
        use crate::effects::CreateTokenEffect;
        Self::new(CreateTokenEffect::you(token, count))
    }

    /// Create an "investigate N times" effect.
    pub fn investigate(count: impl Into<Value>) -> Self {
        use crate::effects::InvestigateEffect;
        Self::new(InvestigateEffect::you(count))
    }

    /// Create an "[player] investigates N times" effect.
    pub fn investigate_player(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::InvestigateEffect;
        Self::new(InvestigateEffect::new(count, player))
    }

    /// Create an "incubate N" effect.
    pub fn incubate(amount: impl Into<Value>, count: impl Into<Value>) -> Self {
        use crate::effects::IncubateEffect;
        Self::new(IncubateEffect::you(amount, count))
    }

    /// Create a "[player] incubates N" effect.
    pub fn incubate_player(
        amount: impl Into<Value>,
        count: impl Into<Value>,
        player: PlayerFilter,
    ) -> Self {
        use crate::effects::IncubateEffect;
        Self::new(IncubateEffect::new(amount, count, player))
    }

    pub fn learn() -> Self {
        use crate::effects::LearnEffect;
        Self::new(LearnEffect::new())
    }

    /// Create a cipher resolution effect.
    pub fn cipher() -> Self {
        use crate::effects::CipherEffect;
        Self::new(CipherEffect::new())
    }

    /// Create an effect that offers casting a copy of a specific encoded card.
    pub fn cast_encoded_card_copy(encoded_card: ObjectId) -> Self {
        use crate::effects::CastEncodedCardCopyEffect;
        Self::new(CastEncodedCardCopyEffect::new(encoded_card))
    }

    /// Create a "create N tokens" effect for a specific player.
    pub fn create_tokens_player(
        token: crate::cards::CardDefinition,
        count: impl Into<Value>,
        controller: PlayerFilter,
    ) -> Self {
        use crate::effects::CreateTokenEffect;
        Self::new(CreateTokenEffect::new(token, count, controller))
    }

    /// Create a "create token copy of target" effect.
    pub fn create_token_copy(target: ChooseSpec) -> Self {
        use crate::effects::CreateTokenCopyEffect;
        Self::new(CreateTokenCopyEffect::one(target))
    }

    /// Create a "create token copy with haste that's exiled at end of combat" effect.
    /// Used for Kiki-Jiki style effects.
    pub fn create_token_copy_kiki_jiki(target: ChooseSpec) -> Self {
        use crate::effects::CreateTokenCopyEffect;
        Self::new(CreateTokenCopyEffect::kiki_jiki_style(target))
    }

    /// Create a "create token copy with haste" effect.
    pub fn create_token_copy_with_haste(target: ChooseSpec) -> Self {
        use crate::effects::CreateTokenCopyEffect;
        Self::new(CreateTokenCopyEffect::with_haste(target))
    }

    /// Create a "put N +1/+1 counters on target" effect.
    pub fn plus_one_counters(count: impl Into<Value>, target: ChooseSpec) -> Self {
        use crate::effects::PutCountersEffect;
        Self::new(PutCountersEffect::plus_one_counters(count, target))
    }

    /// Create a "put counters on target" effect.
    pub fn put_counters(
        counter_type: CounterType,
        count: impl Into<Value>,
        target: ChooseSpec,
    ) -> Self {
        use crate::effects::PutCountersEffect;
        Self::new(PutCountersEffect::new(counter_type, count, target))
    }

    /// Create a "double counters on target" effect.
    pub fn double_counters(counter_type: Option<CounterType>, target: ChooseSpec) -> Self {
        use crate::effects::DoubleCountersEffect;
        Self::new(DoubleCountersEffect::new(counter_type, target))
    }

    /// Create a "put counters on source" effect.
    pub fn put_counters_on_source(counter_type: CounterType, count: impl Into<Value>) -> Self {
        use crate::effects::PutCountersEffect;
        Self::new(PutCountersEffect::on_source(counter_type, count))
    }

    /// Create a "remove counters from target" effect.
    pub fn remove_counters(
        counter_type: CounterType,
        count: impl Into<Value>,
        target: ChooseSpec,
    ) -> Self {
        use crate::effects::RemoveCountersEffect;
        Self::new(RemoveCountersEffect::new(counter_type, count, target))
    }

    /// Create an effect for removing counters from among matching permanents.
    pub fn remove_any_counters_among(
        count: u32,
        filter: crate::filter::ObjectFilter,
        counter_type: Option<CounterType>,
    ) -> Self {
        use crate::effects::RemoveAnyCountersAmongEffect;
        Self::new(RemoveAnyCountersAmongEffect::new(count, filter).with_counter_type(counter_type))
    }

    /// Create an effect for removing a chosen number of counters from among matching permanents.
    pub fn remove_dynamic_counters_among(
        min_count: u32,
        max_count: u32,
        filter: crate::filter::ObjectFilter,
        counter_type: Option<CounterType>,
        display_x: bool,
    ) -> Self {
        use crate::effects::RemoveAnyCountersAmongEffect;
        Self::new(
            RemoveAnyCountersAmongEffect::dynamic(min_count, max_count, filter, display_x)
                .with_counter_type(counter_type),
        )
    }

    /// Create an effect for removing any number of counters from the source.
    pub fn remove_any_counters_from_source(
        counter_type: Option<CounterType>,
        display_x: bool,
    ) -> Self {
        use crate::effects::RemoveAnyCountersFromSourceEffect;
        let effect = if display_x {
            RemoveAnyCountersFromSourceEffect::x(counter_type)
        } else {
            RemoveAnyCountersFromSourceEffect::any_number(counter_type)
        };
        Self::new(effect)
    }

    /// Create an effect for removing all matching counters from the source.
    pub fn remove_all_counters_from_source(counter_type: Option<CounterType>) -> Self {
        Self::new(crate::effects::RemoveAnyCountersFromSourceEffect::all(
            counter_type,
        ))
    }

    /// Create a "remove up to N counters from target" effect (player chooses how many).
    pub fn remove_up_to_counters(
        counter_type: CounterType,
        max_count: impl Into<Value>,
        target: ChooseSpec,
    ) -> Self {
        use crate::effects::RemoveUpToCountersEffect;
        Self::new(RemoveUpToCountersEffect::new(
            counter_type,
            max_count,
            target,
        ))
    }

    /// Create a "remove up to N counters of any type from target" effect.
    pub fn remove_up_to_any_counters(max_count: impl Into<Value>, target: ChooseSpec) -> Self {
        use crate::effects::RemoveUpToAnyCountersEffect;
        Self::new(RemoveUpToAnyCountersEffect::new(max_count, target))
    }

    /// Create a mandatory "remove N counters of any type from target" effect.
    pub fn remove_any_counters(count: impl Into<Value>, target: ChooseSpec) -> Self {
        use crate::effects::RemoveUpToAnyCountersEffect;
        Self::new(RemoveUpToAnyCountersEffect::exact(count, target))
    }

    /// Create an effect that reveals cards from your hand.
    pub fn reveal_from_hand(
        count: impl Into<Value>,
        card_type: Option<crate::types::CardType>,
        color_filter: Option<crate::color::ColorSet>,
    ) -> Self {
        use crate::effects::RevealFromHandEffect;
        Self::new(RevealFromHandEffect::with_color_filter(
            count,
            card_type,
            color_filter,
        ))
    }

    /// Create a "move counters from one permanent to another" effect.
    pub fn move_counters(
        counter_type: CounterType,
        count: impl Into<Value>,
        from: ChooseSpec,
        to: ChooseSpec,
    ) -> Self {
        use crate::effects::MoveCountersEffect;
        Self::new(MoveCountersEffect::new(counter_type, count, from, to))
    }

    /// Create a "move all counters from one creature to another" effect (Fate Transfer).
    pub fn move_all_counters(from: ChooseSpec, to: ChooseSpec) -> Self {
        use crate::effects::MoveAllCountersEffect;
        Self::new(MoveAllCountersEffect::new(from, to))
    }

    /// Create a "move one counter from one permanent to another" effect.
    pub fn move_one_counter(from: ChooseSpec, to: ChooseSpec) -> Self {
        use crate::effects::MoveOneCounterEffect;
        Self::new(MoveOneCounterEffect::new(from, to))
    }

    /// Create a "proliferate" effect.
    pub fn proliferate(count: impl Into<Value>) -> Self {
        use crate::effects::ProliferateEffect;
        Self::new(ProliferateEffect::new(count))
    }

    /// Create a "+N/+M" effect with explicit duration.
    pub fn pump(
        power: impl Into<Value>,
        toughness: impl Into<Value>,
        target: ChooseSpec,
        duration: Until,
    ) -> Self {
        use crate::effects::ModifyPowerToughnessEffect;
        Self::new(ModifyPowerToughnessEffect::new(
            target, power, toughness, duration,
        ))
    }

    /// Create a "set base power/toughness to N/M" effect with explicit duration.
    pub fn set_base_power_toughness(
        power: impl Into<Value>,
        toughness: impl Into<Value>,
        target: ChooseSpec,
        duration: Until,
    ) -> Self {
        use crate::effects::SetBasePowerToughnessEffect;
        Self::new(SetBasePowerToughnessEffect::new(
            target, power, toughness, duration,
        ))
    }

    /// Create a "+N/+M" effect for all creatures matching a filter with explicit duration.
    pub fn pump_all(
        filter: ObjectFilter,
        power: impl Into<Value>,
        toughness: impl Into<Value>,
        duration: Until,
    ) -> Self {
        use crate::effects::ModifyPowerToughnessAllEffect;
        Self::new(ModifyPowerToughnessAllEffect::new(
            filter, power, toughness, duration,
        ))
    }

    /// Create a "+X/+X per count" effect with explicit duration.
    pub fn pump_for_each(
        target: ChooseSpec,
        power_per: i32,
        toughness_per: i32,
        count: Value,
        duration: Until,
    ) -> Self {
        use crate::effects::ModifyPowerToughnessForEachEffect;
        Self::new(ModifyPowerToughnessForEachEffect::new(
            target,
            power_per,
            toughness_per,
            count,
            duration,
        ))
    }

    /// Create a "fight" effect.
    pub fn fight(creature1: ChooseSpec, creature2: ChooseSpec) -> Self {
        use crate::effects::FightEffect;
        Self::new(FightEffect::new(creature1, creature2))
    }

    /// Create a "prevent damage" effect with explicit duration.
    pub fn prevent_damage(amount: impl Into<Value>, target: ChooseSpec, duration: Until) -> Self {
        use crate::effects::PreventDamageEffect;
        Self::new(PreventDamageEffect::new(amount, target, duration))
    }

    /// Create a "prevent all damage" effect.
    pub fn prevent_all_damage(until: Until) -> Self {
        use crate::effects::PreventAllDamageEffect;
        Self::new(PreventAllDamageEffect::all(until))
    }

    /// Create a "prevent all combat damage" effect.
    pub fn prevent_all_combat_damage(until: Until) -> Self {
        use crate::effects::{CombatDamagePreventionTarget, PreventAllCombatDamageEffect};
        Self::new(PreventAllCombatDamageEffect::new(
            CombatDamagePreventionTarget::All,
            until,
        ))
    }

    /// Make a chosen object assign no combat damage for a duration.
    pub fn assign_no_combat_damage(source: ChooseSpec, until: Until) -> Self {
        use crate::effects::AssignNoCombatDamageEffect;
        Self::new(AssignNoCombatDamageEffect::new(source, until))
    }

    /// Create a "prevent all combat damage from a chosen source" effect.
    pub fn prevent_all_combat_damage_from(source: ChooseSpec, until: Until) -> Self {
        use crate::effects::PreventAllCombatDamageFromEffect;
        Self::new(PreventAllCombatDamageFromEffect::new(source, until))
    }

    /// Create a "prevent all combat damage to players" effect.
    pub fn prevent_all_combat_damage_to_players(until: Until) -> Self {
        use crate::effects::{CombatDamagePreventionTarget, PreventAllCombatDamageEffect};
        Self::new(PreventAllCombatDamageEffect::new(
            CombatDamagePreventionTarget::Players,
            until,
        ))
    }

    /// Create a "prevent all combat damage to you" effect.
    pub fn prevent_all_combat_damage_to_you(until: Until) -> Self {
        use crate::effects::{CombatDamagePreventionTarget, PreventAllCombatDamageEffect};
        Self::new(PreventAllCombatDamageEffect::new(
            CombatDamagePreventionTarget::You,
            until,
        ))
    }

    /// Create a "prevent all combat damage from sources matching a filter" effect.
    pub fn prevent_all_combat_damage_from_filter(
        source_filter: ObjectFilter,
        until: Until,
    ) -> Self {
        use crate::effects::PreventAllDamageEffect;
        use crate::prevention::DamageFilter;
        let mut damage_filter = DamageFilter::combat();
        damage_filter.from_source = Some(source_filter);
        Self::new(PreventAllDamageEffect::all_with_filter(
            damage_filter,
            until,
        ))
    }

    /// Create a "prevent all damage to matching permanents" effect.
    pub fn prevent_all_damage_to(filter: ObjectFilter, until: Until) -> Self {
        use crate::effects::PreventAllDamageEffect;
        Self::new(PreventAllDamageEffect::matching(filter, until))
    }

    /// Create a "prevent all damage to target" effect.
    pub fn prevent_all_damage_to_target(target: ChooseSpec, until: Until) -> Self {
        use crate::effects::PreventAllDamageToTargetEffect;
        Self::new(PreventAllDamageToTargetEffect::new(target, until))
    }

    /// Create a "grant abilities to all matching creatures" effect with explicit duration.
    pub fn grant_abilities_all(
        filter: ObjectFilter,
        abilities: Vec<crate::static_abilities::StaticAbility>,
        duration: Until,
    ) -> Self {
        use crate::effects::GrantAbilitiesAllEffect;
        Self::new(GrantAbilitiesAllEffect::new(filter, abilities, duration))
    }

    /// Create an "add mana" effect.
    pub fn add_mana(mana: Vec<ManaSymbol>) -> Self {
        use crate::effects::AddManaEffect;
        Self::new(AddManaEffect::you(mana))
    }

    /// Create an "add mana" effect for a specific player.
    pub fn add_mana_player(mana: Vec<ManaSymbol>, player: PlayerFilter) -> Self {
        use crate::effects::AddManaEffect;
        Self::new(AddManaEffect::new(mana, player))
    }

    /// Create an "add colorless mana" effect.
    pub fn add_colorless_mana(amount: impl Into<Value>) -> Self {
        use crate::effects::AddColorlessManaEffect;
        Self::new(AddColorlessManaEffect::you(amount))
    }

    /// Create an "add colorless mana" effect for a specific player.
    pub fn add_colorless_mana_player(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::AddColorlessManaEffect;
        Self::new(AddColorlessManaEffect::new(amount, player))
    }

    /// Create an "add mana of any color" effect (can choose different colors).
    pub fn add_mana_of_any_color(amount: impl Into<Value>) -> Self {
        use crate::effects::AddManaOfAnyColorEffect;
        Self::new(AddManaOfAnyColorEffect::you(amount))
    }

    /// Create an "add mana of different colors" effect.
    pub fn add_mana_of_different_colors(amount: impl Into<Value>) -> Self {
        use crate::effects::AddManaOfAnyColorEffect;
        Self::new(AddManaOfAnyColorEffect::you_distinct(amount))
    }

    /// Create an "add mana of any color" effect for a specific player.
    pub fn add_mana_of_any_color_player(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::AddManaOfAnyColorEffect;
        Self::new(AddManaOfAnyColorEffect::new(amount, player))
    }

    /// Create an "add mana of different colors" effect for a specific player.
    pub fn add_mana_of_different_colors_player(
        amount: impl Into<Value>,
        player: PlayerFilter,
    ) -> Self {
        use crate::effects::AddManaOfAnyColorEffect;
        Self::new(AddManaOfAnyColorEffect::distinct(amount, player))
    }

    /// Create an "add mana of restricted colors" effect (can choose different colors).
    pub fn add_mana_of_any_color_restricted(
        amount: impl Into<Value>,
        colors: Vec<crate::color::Color>,
    ) -> Self {
        use crate::effects::AddManaOfAnyColorEffect;
        Self::new(AddManaOfAnyColorEffect::you_restricted(amount, colors))
    }

    /// Create an "add mana of restricted different colors" effect.
    pub fn add_mana_of_different_colors_restricted(
        amount: impl Into<Value>,
        colors: Vec<crate::color::Color>,
    ) -> Self {
        use crate::effects::AddManaOfAnyColorEffect;
        Self::new(AddManaOfAnyColorEffect::you_restricted_distinct(
            amount, colors,
        ))
    }

    /// Create an "add mana of restricted colors" effect for a specific player.
    pub fn add_mana_of_any_color_restricted_player(
        amount: impl Into<Value>,
        player: PlayerFilter,
        colors: Vec<crate::color::Color>,
    ) -> Self {
        use crate::effects::AddManaOfAnyColorEffect;
        Self::new(AddManaOfAnyColorEffect::restricted(amount, player, colors))
    }

    /// Create an "add mana of restricted different colors" effect for a specific player.
    pub fn add_mana_of_different_colors_restricted_player(
        amount: impl Into<Value>,
        player: PlayerFilter,
        colors: Vec<crate::color::Color>,
    ) -> Self {
        use crate::effects::AddManaOfAnyColorEffect;
        Self::new(AddManaOfAnyColorEffect::restricted_distinct(
            amount, player, colors,
        ))
    }

    /// Create an "add mana of any one color" effect (all must be same color).
    pub fn add_mana_of_any_one_color(amount: impl Into<Value>) -> Self {
        use crate::effects::AddManaOfAnyOneColorEffect;
        Self::new(AddManaOfAnyOneColorEffect::you(amount))
    }

    /// Create an "add mana of any one color" effect for a specific player.
    pub fn add_mana_of_any_one_color_player(
        amount: impl Into<Value>,
        player: PlayerFilter,
    ) -> Self {
        use crate::effects::AddManaOfAnyOneColorEffect;
        Self::new(AddManaOfAnyOneColorEffect::new(amount, player))
    }

    /// Create an "add mana constrained by what matching lands could produce" effect.
    pub fn add_mana_of_land_produced_types_player(
        amount: impl Into<Value>,
        player: PlayerFilter,
        land_filter: ObjectFilter,
        allow_colorless: bool,
        same_type: bool,
    ) -> Self {
        use crate::effects::AddManaOfLandProducedTypesEffect;
        Self::new(AddManaOfLandProducedTypesEffect::new(
            amount,
            player,
            land_filter,
            allow_colorless,
            same_type,
        ))
    }

    /// Create an "add mana from commander color identity" effect.
    pub fn add_mana_from_commander_color_identity(amount: impl Into<Value>) -> Self {
        use crate::effects::AddManaFromCommanderColorIdentityEffect;
        Self::new(AddManaFromCommanderColorIdentityEffect::you(amount))
    }

    /// Create an "add mana from commander color identity" effect for a specific player.
    pub fn add_mana_from_commander_color_identity_player(
        amount: impl Into<Value>,
        player: PlayerFilter,
    ) -> Self {
        use crate::effects::AddManaFromCommanderColorIdentityEffect;
        Self::new(AddManaFromCommanderColorIdentityEffect::new(amount, player))
    }

    /// Create a "tap target permanent" effect.
    pub fn tap(target: ChooseSpec) -> Self {
        use crate::effects::TapEffect;
        Self::new(TapEffect::target(target))
    }

    /// Create an "untap target permanent" effect.
    pub fn untap(target: ChooseSpec) -> Self {
        use crate::effects::UntapEffect;
        Self::new(UntapEffect::target(target))
    }

    /// Create a "phase out target permanent" effect.
    pub fn phase_out(target: ChooseSpec) -> Self {
        use crate::effects::PhaseOutEffect;
        Self::new(PhaseOutEffect::target(target))
    }

    /// Create a "phase in target permanent" effect.
    pub fn phase_in(target: ChooseSpec) -> Self {
        use crate::effects::PhaseInEffect;
        Self::new(PhaseInEffect::target(target))
    }

    /// Create a "tap all permanents matching filter" effect.
    pub fn tap_all(filter: ObjectFilter) -> Self {
        use crate::effects::TapEffect;
        Self::new(TapEffect::all(filter))
    }

    /// Create a "tap the source permanent" effect.
    ///
    /// Used for cost effects that require tapping the ability's source.
    pub fn tap_source() -> Self {
        use crate::effects::TapEffect;
        Self::new(TapEffect::source())
    }

    /// Create an "exile card(s) from hand as cost" effect.
    ///
    /// Used for alternative casting costs like Force of Will.
    /// The controller exiles the specified number of cards from their hand,
    /// optionally filtered by color.
    ///
    /// Note: This effect requires player choice when there are more cards
    /// than needed. The game loop handles prompting for the selection.
    pub fn exile_from_hand_as_cost(
        count: u32,
        color_filter: Option<crate::color::ColorSet>,
    ) -> Self {
        use crate::effects::ExileEffect;

        let mut filter = ObjectFilter::default()
            .in_zone(Zone::Hand)
            .owned_by(PlayerFilter::You)
            .other();
        if let Some(colors) = color_filter {
            filter = filter.with_colors(colors);
        }

        Self::new(ExileEffect::with_spec(
            ChooseSpec::Object(filter).with_count(ChoiceCount::exactly(count as usize)),
        ))
    }

    /// Create an "exile cards from your graveyard" cost effect.
    pub fn exile_from_graveyard_as_cost(count: u32, filter: ObjectFilter) -> Self {
        use crate::effects::ExileEffect;

        Self::new(ExileEffect::with_spec(
            ChooseSpec::Object(filter).with_count(ChoiceCount::exactly(count as usize)),
        ))
    }

    /// Create an "exile the source object" cost effect.
    pub fn exile_source_as_cost() -> Self {
        use crate::effects::ExileEffect;
        Self::new(ExileEffect::with_spec(ChooseSpec::Source))
    }

    /// Create an "untap all permanents matching filter" effect.
    pub fn untap_all(filter: ObjectFilter) -> Self {
        use crate::effects::UntapEffect;
        Self::new(UntapEffect::all(filter))
    }

    /// Create a "clear all damage from target creature" effect.
    pub fn clear_damage(target: ChooseSpec) -> Self {
        use crate::effects::ClearDamageEffect;
        Self::new(ClearDamageEffect::new(target))
    }

    /// Create a CR 701.69a heal effect for an exact amount of marked damage.
    pub fn heal_damage(target: ChooseSpec, amount: impl Into<Value>) -> Self {
        use crate::effects::HealDamageEffect;
        Self::new(HealDamageEffect::exact(target, amount))
    }

    /// Create a CR 701.69a heal effect that removes all marked damage.
    pub fn heal_all_damage(target: ChooseSpec) -> Self {
        use crate::effects::HealDamageEffect;
        Self::new(HealDamageEffect::all(target))
    }

    /// Create a "monstrosity N" effect.
    pub fn monstrosity(n: impl Into<Value>) -> Self {
        use crate::effects::MonstrosityEffect;
        Self::new(MonstrosityEffect::new(n))
    }

    /// Create an evolve resolution effect for this source creature.
    pub fn evolve_source() -> Self {
        use crate::effects::EvolveEffect;
        Self::new(EvolveEffect::new())
    }

    /// Create a renown resolution effect for this source creature.
    pub fn renown_source(amount: u32) -> Self {
        use crate::effects::RenownEffect;
        Self::new(RenownEffect::new(amount))
    }

    /// Create a "regenerate" effect with explicit duration.
    pub fn regenerate(target: ChooseSpec, duration: Until) -> Self {
        use crate::effects::RegenerateEffect;
        Self::new(RegenerateEffect::new(target, duration))
    }

    /// Create a "transform" effect for double-faced cards.
    pub fn transform(target: ChooseSpec) -> Self {
        use crate::effects::TransformEffect;
        Self::new(TransformEffect::new(target))
    }

    /// Create a "meld" effect for meld pairs.
    pub fn meld(result_name: impl Into<String>) -> Self {
        use crate::effects::MeldEffect;
        Self::new(MeldEffect::new(result_name))
    }

    /// Create a "convert" effect for double-faced cards.
    pub fn convert(target: ChooseSpec) -> Self {
        use crate::effects::ConvertEffect;
        Self::new(ConvertEffect::new(target))
    }

    /// Create a "flip" effect for flip cards.
    pub fn flip(target: ChooseSpec) -> Self {
        use crate::effects::FlipEffect;
        Self::new(FlipEffect::new(target))
    }

    /// Create a "create emblem" effect.
    pub fn create_emblem(emblem: EmblemDescription) -> Self {
        use crate::effects::CreateEmblemEffect;
        Self::new(CreateEmblemEffect::new(emblem))
    }

    /// Create a unified grant effect.
    ///
    /// This is the preferred way to create effects that grant abilities or
    /// alternative casting methods to cards.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// // Grant flashback until end of turn (Snapcaster Mage)
    /// Effect::grant(
    ///     Grantable::flashback_from_cards_mana_cost(),
    ///     target,
    ///     GrantDuration::UntilEndOfTurn,
    /// )
    ///
    /// // Grant flying until end of turn
    /// Effect::grant(
    ///     Grantable::ability(StaticAbility::flying()),
    ///     target,
    ///     GrantDuration::UntilEndOfTurn,
    /// )
    /// ```
    pub fn grant(
        grantable: crate::grant::Grantable,
        target: ChooseSpec,
        duration: crate::grant::GrantDuration,
    ) -> Self {
        use crate::effects::GrantEffect;
        Self::new(GrantEffect::new(grantable, target, duration))
    }

    /// Create a unified filter-based grant effect from a shared grant spec.
    pub fn grant_by_spec(
        spec: crate::grant::GrantSpec,
        player: crate::target::PlayerFilter,
        duration: crate::grant::GrantDuration,
    ) -> Self {
        use crate::effects::GrantBySpecEffect;
        Self::new(GrantBySpecEffect::new(spec, player, duration))
    }

    /// Create a one-shot effect that lets a player cast a matching spell from a
    /// zone without paying its mana cost.
    pub fn may_cast_matching_spell_without_paying_mana_cost(
        player: crate::target::PlayerFilter,
        filter: crate::target::ObjectFilter,
        zone: Zone,
    ) -> Self {
        use crate::effects::MayCastMatchingSpellWithoutPayingManaCostEffect;
        Self::new(MayCastMatchingSpellWithoutPayingManaCostEffect::new(
            player, filter, zone,
        ))
    }

    /// Create an effect that grants the next matching spell this turn a static ability.
    pub fn grant_next_spell_ability_this_turn(
        player: crate::target::PlayerFilter,
        filter: crate::target::ObjectFilter,
        ability: crate::ability::Ability,
    ) -> Self {
        use crate::effects::GrantNextSpellAbilityEffect;
        Self::new(GrantNextSpellAbilityEffect::new(player, filter, ability))
    }

    /// Create an effect that grants an ability directly to an object.
    ///
    /// This is useful for effects like saga chapters that say "this permanent gains ...".
    pub fn grant_object_ability(ability: crate::ability::Ability, target: ChooseSpec) -> Self {
        use crate::effects::GrantObjectAbilityEffect;
        Self::new(GrantObjectAbilityEffect::new(ability, target))
    }

    /// Create an effect that grants an ability directly to the source object.
    pub fn grant_object_ability_to_source(ability: crate::ability::Ability) -> Self {
        use crate::effects::GrantObjectAbilityEffect;
        Self::new(GrantObjectAbilityEffect::to_source(ability))
    }

    /// Create an "attach to" effect for Auras and Equipment.
    pub fn attach_to(target: ChooseSpec) -> Self {
        use crate::effects::AttachToEffect;
        Self::new(AttachToEffect::new(target))
    }

    /// Create an effect that attaches one or more objects to a target object.
    pub fn attach_objects(objects: ChooseSpec, target: ChooseSpec) -> Self {
        use crate::effects::AttachObjectsEffect;
        Self::new(AttachObjectsEffect::new(objects, target))
    }

    /// Create an effect that unattaches one or more attached objects.
    pub fn unattach_objects(objects: ChooseSpec) -> Self {
        use crate::effects::UnattachObjectsEffect;
        Self::new(UnattachObjectsEffect::new(objects))
    }

    /// Create a "mill N cards" effect.
    pub fn mill(count: impl Into<Value>) -> Self {
        use crate::effects::MillEffect;
        Self::new(MillEffect::you(count))
    }

    /// Create a "mill N cards" effect for a specific player.
    pub fn mill_player(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::MillEffect;
        Self::new(MillEffect::new(count, player))
    }

    /// Create an "exile top N cards of library" effect for a specific player.
    pub fn exile_top_of_library_player(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::ExileTopOfLibraryEffect;
        Self::new(ExileTopOfLibraryEffect::new(count, player))
    }

    /// Create a "shuffle library" effect.
    pub fn shuffle_library() -> Self {
        use crate::effects::ShuffleLibraryEffect;
        Self::new(ShuffleLibraryEffect::you())
    }

    /// Create a "shuffle library" effect for a specific player.
    pub fn shuffle_library_player(player: PlayerFilter) -> Self {
        use crate::effects::ShuffleLibraryEffect;
        Self::new(ShuffleLibraryEffect::new(player))
    }

    /// Create a "shuffle graveyard into library" effect for a specific player.
    pub fn shuffle_graveyard_into_library_player(player: PlayerFilter) -> Self {
        use crate::effects::ShuffleGraveyardIntoLibraryEffect;
        Self::new(ShuffleGraveyardIntoLibraryEffect::new(player))
    }

    /// Create a "shuffle hand and graveyard into library" effect for a specific player.
    pub fn shuffle_hand_and_graveyard_into_library_player(player: PlayerFilter) -> Self {
        use crate::effects::ShuffleHandAndGraveyardIntoLibraryEffect;
        Self::new(ShuffleHandAndGraveyardIntoLibraryEffect::new(player))
    }

    pub fn shuffle_hand_graveyard_and_owned_permanents_into_library_player(
        player: PlayerFilter,
    ) -> Self {
        use crate::effects::ShuffleHandAndGraveyardIntoLibraryEffect;
        Self::new(ShuffleHandAndGraveyardIntoLibraryEffect::including_owned_permanents(player))
    }

    /// Create a "reorder graveyard" effect for a specific player.
    pub fn reorder_graveyard_player(player: PlayerFilter) -> Self {
        use crate::effects::ReorderGraveyardEffect;
        Self::new(ReorderGraveyardEffect::new(player))
    }

    /// Create a "poison counters" effect.
    pub fn poison_counters(count: impl Into<Value>) -> Self {
        use crate::effects::PoisonCountersEffect;
        Self::new(PoisonCountersEffect::you(count))
    }

    /// Create a "poison counters" effect for a specific player.
    pub fn poison_counters_player(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::PoisonCountersEffect;
        Self::new(PoisonCountersEffect::new(count, player))
    }

    /// Create an "energy counters" effect.
    pub fn energy_counters(count: impl Into<Value>) -> Self {
        use crate::effects::EnergyCountersEffect;
        Self::new(EnergyCountersEffect::you(count))
    }

    /// Create an "energy counters" effect for a specific player.
    pub fn energy_counters_player(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::EnergyCountersEffect;
        Self::new(EnergyCountersEffect::new(count, player))
    }

    /// Create a "ticket counters" effect.
    pub fn ticket_counters(count: impl Into<Value>) -> Self {
        use crate::effects::TicketCountersEffect;
        Self::new(TicketCountersEffect::you(count))
    }

    /// Create a "ticket counters" effect for a specific player.
    pub fn ticket_counters_player(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::TicketCountersEffect;
        Self::new(TicketCountersEffect::new(count, player))
    }

    /// Create an "experience counters" effect.
    pub fn experience_counters(count: impl Into<Value>) -> Self {
        use crate::effects::ExperienceCountersEffect;
        Self::new(ExperienceCountersEffect::you(count))
    }

    /// Create an "experience counters" effect for a specific player.
    pub fn experience_counters_player(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::ExperienceCountersEffect;
        Self::new(ExperienceCountersEffect::new(count, player))
    }

    pub fn player_counters(
        counter_type: crate::object::CounterType,
        count: impl Into<Value>,
        player: PlayerFilter,
    ) -> Self {
        use crate::effects::PlayerCountersEffect;
        Self::new(PlayerCountersEffect::new(counter_type, count, player))
    }

    /// Flip a coin for the specified player.
    pub fn flip_coin(player: PlayerFilter) -> Self {
        use crate::effects::FlipCoinEffect;
        Self::new(FlipCoinEffect::new(player))
    }

    /// Flip a coin where the instruction cares only about heads or tails.
    pub fn flip_coin_for_face(player: PlayerFilter) -> Self {
        use crate::effects::FlipCoinEffect;
        Self::new(FlipCoinEffect::face_only(player))
    }

    /// Roll a die with the given number of sides for the specified player.
    pub fn roll_die(sides: u32, player: PlayerFilter) -> Self {
        use crate::effects::RollDieEffect;
        Self::new(RollDieEffect::new(player, sides))
    }

    /// Roll a die, preserving source text such as "four-sided die" for rendering.
    pub fn roll_die_with_die_text(
        sides: u32,
        player: PlayerFilter,
        die_text: Option<String>,
    ) -> Self {
        use crate::effects::RollDieEffect;
        Self::new(RollDieEffect::new_with_die_text(player, sides, die_text))
    }

    pub fn roll_dice_choose_result_with_die_text(
        count: u32,
        sides: u32,
        player: PlayerFilter,
        die_text: Option<String>,
    ) -> Self {
        use crate::effects::RollDiceChooseResultEffect;

        Self::new(RollDiceChooseResultEffect::new_with_die_text(
            player, count, sides, die_text,
        ))
    }

    // === Effect composition builders ===

    /// Wrap an effect with an ID for later reference.
    ///
    /// Example: Label a damage effect so we can reference how much damage was dealt.
    /// ```ignore
    /// Effect::with_id(0, Effect::deal_damage(3, target))
    /// ```
    pub fn with_id(id: u32, effect: Effect) -> Self {
        use crate::effects::WithIdEffect;
        Self::new(WithIdEffect::new(EffectId(id), effect))
    }

    /// "You may X" - wrap effects in a player choice.
    ///
    /// Example: "You may draw a card."
    /// ```ignore
    /// Effect::may(vec![Effect::draw(1)])
    ///
    /// // "You may sacrifice a creature" - composed effects
    /// Effect::may(vec![
    ///     Effect::choose_objects(ObjectFilter::creature().you_control(), 1, PlayerFilter::You, "sac"),
    ///     Effect::sacrifice(ChooseSpec::tagged("sac")),
    /// ])
    /// ```
    pub fn may(effects: Vec<Effect>) -> Self {
        use crate::effects::MayEffect;
        Self::new(MayEffect::new(effects))
    }

    /// "[player] may X" - wrap effects in a choice made by the specified player.
    pub fn may_player(player: PlayerFilter, effects: Vec<Effect>) -> Self {
        use crate::effects::MayEffect;
        Self::new(MayEffect::new_for_player(effects, player))
    }

    /// "You may X" - wrap a single effect in a player choice (convenience).
    ///
    /// Example: "You may draw a card."
    /// ```ignore
    /// Effect::may_single(Effect::draw(1))
    /// ```
    pub fn may_single(effect: Effect) -> Self {
        use crate::effects::MayEffect;
        Self::new(MayEffect::single(effect))
    }

    /// "X unless you/they pay {mana}" - execute effects unless the player pays.
    ///
    /// Example: "Sacrifice this creature unless you pay {U}."
    /// ```ignore
    /// Effect::unless_pays(
    ///     vec![Effect::sacrifice_self()],
    ///     PlayerFilter::You,
    ///     vec![ManaSymbol::Blue],
    /// )
    /// ```
    pub fn unless_pays(effects: Vec<Effect>, player: PlayerFilter, mana: Vec<ManaSymbol>) -> Self {
        Self::unless_pays_with_life(effects, player, mana, None)
    }

    /// "X unless you/they pay [cost]" with a composable total cost.
    pub fn unless_pays_total_cost(
        effects: Vec<Effect>,
        player: PlayerFilter,
        cost: crate::cost::TotalCost,
    ) -> Self {
        Self::new(crate::effects::UnlessPaysEffect::new_total_cost(
            effects, player, cost,
        ))
    }

    /// Cumulative upkeep payment: execute `payment` once per age counter, or
    /// execute `failure` if the player declines or cannot complete payment.
    pub fn cumulative_upkeep(
        payment: Vec<Effect>,
        player: PlayerFilter,
        failure: Vec<Effect>,
    ) -> Self {
        Self::new(crate::effects::CumulativeUpkeepEffect::new(
            player, payment, failure,
        ))
    }

    /// "X unless you/they pay {mana} and/or life" - execute effects unless paid.
    pub fn unless_pays_with_life(
        effects: Vec<Effect>,
        player: PlayerFilter,
        mana: Vec<ManaSymbol>,
        life: Option<Value>,
    ) -> Self {
        Self::unless_pays_with_life_and_additional(effects, player, mana, life, None)
    }

    /// "X unless you/they pay {mana}, optional life, and optional dynamic additional generic mana"
    /// - execute effects unless paid.
    pub fn unless_pays_with_life_and_additional(
        effects: Vec<Effect>,
        player: PlayerFilter,
        mana: Vec<ManaSymbol>,
        life: Option<Value>,
        additional_generic: Option<Value>,
    ) -> Self {
        Self::unless_pays_with_life_and_additional_and_x(
            effects,
            player,
            mana,
            life,
            additional_generic,
            None,
        )
    }

    /// "X unless you/they pay [mana] and optional life/additional/X binding" -
    /// execute effects unless paid.
    pub fn unless_pays_with_life_and_additional_and_x(
        effects: Vec<Effect>,
        player: PlayerFilter,
        mana: Vec<ManaSymbol>,
        life: Option<Value>,
        additional_generic: Option<Value>,
        x_value: Option<Value>,
    ) -> Self {
        Self::unless_pays_with_life_additional_and_multiplier_and_x(
            effects,
            player,
            mana,
            life,
            additional_generic,
            None,
            x_value,
        )
    }

    /// "X unless you/they pay [mana] and optional life/additional/multiplier" -
    /// execute effects unless paid.
    pub fn unless_pays_with_life_additional_and_multiplier(
        effects: Vec<Effect>,
        player: PlayerFilter,
        mana: Vec<ManaSymbol>,
        life: Option<Value>,
        additional_generic: Option<Value>,
        mana_multiplier: Option<Value>,
    ) -> Self {
        Self::unless_pays_with_life_additional_and_multiplier_and_x(
            effects,
            player,
            mana,
            life,
            additional_generic,
            mana_multiplier,
            None,
        )
    }

    /// "X unless you/they pay [mana] and optional life/additional/multiplier/X binding" -
    /// execute effects unless paid.
    pub fn unless_pays_with_life_additional_and_multiplier_and_x(
        effects: Vec<Effect>,
        player: PlayerFilter,
        mana: Vec<ManaSymbol>,
        life: Option<Value>,
        additional_generic: Option<Value>,
        mana_multiplier: Option<Value>,
        x_value: Option<Value>,
    ) -> Self {
        use crate::effects::UnlessPaysEffect;
        Self::new(
            UnlessPaysEffect::new_with_life_and_additional_and_multiplier_and_x(
                effects,
                player,
                mana,
                life,
                additional_generic,
                mana_multiplier,
                x_value,
            ),
        )
    }

    /// "X unless you/they [action]" - execute effects unless the player performs an action.
    ///
    /// Example: "Sacrifice this creature unless you sacrifice another creature."
    pub fn unless_action(
        effects: Vec<Effect>,
        alternative: Vec<Effect>,
        player: PlayerFilter,
    ) -> Self {
        use crate::effects::UnlessActionEffect;
        Self::new(UnlessActionEffect::new(effects, alternative, player))
    }

    /// "If [prior effect satisfied predicate], then [effects]."
    ///
    /// Example: "If you do, draw two cards."
    /// ```ignore
    /// Effect::if_then(EffectId(0), EffectPredicate::Happened, vec![Effect::draw(2)])
    /// ```
    pub fn if_then(condition: EffectId, predicate: EffectPredicate, then: Vec<Effect>) -> Self {
        use crate::effects::IfEffect;
        Self::new(IfEffect::new(condition, predicate, then, vec![]))
    }

    /// "If [prior effect satisfied predicate], then [then], else [else_]."
    ///
    /// Example: "If you don't, you lose the game."
    /// ```ignore
    /// Effect::if_then_else(
    ///     EffectId(0),
    ///     EffectPredicate::Happened,
    ///     vec![],
    ///     vec![Effect::LoseTheGame { player: PlayerFilter::You }],
    /// )
    /// ```
    pub fn if_then_else(
        condition: EffectId,
        predicate: EffectPredicate,
        then: Vec<Effect>,
        else_: Vec<Effect>,
    ) -> Self {
        use crate::effects::IfEffect;
        Self::new(IfEffect::new(condition, predicate, then, else_))
    }

    /// Create a reflexive triggered ability based on a prior effect result.
    ///
    /// Example: "When you do, target player draws two cards."
    pub fn reflexive_trigger(
        condition: EffectId,
        predicate: EffectPredicate,
        effects: Vec<Effect>,
        choices: Vec<ChooseSpec>,
    ) -> Self {
        use crate::effects::ReflexiveTriggerEffect;
        Self::new(ReflexiveTriggerEffect::new(
            condition, predicate, effects, choices,
        ))
    }

    /// Repeat a compiled process while a tracked effect result keeps matching.
    pub fn repeat_process(
        effects: Vec<Effect>,
        condition: EffectId,
        predicate: EffectPredicate,
    ) -> Self {
        use crate::effects::RepeatProcessEffect;
        Self::new(RepeatProcessEffect::new(effects, condition, predicate))
    }

    /// Repeat a compiled sequence a resolved number of times.
    pub fn repeat_effects(count: Value, effects: Vec<Effect>) -> Self {
        use crate::effects::RepeatEffectsEffect;
        Self::new(RepeatEffectsEffect::new(count, effects))
    }

    /// Create a "for each object matching filter" effect.
    ///
    /// Example: "For each creature you control, gain 1 life."
    /// ```ignore
    /// Effect::for_each(ObjectFilter::creature().you_control(), vec![Effect::gain_life(1)])
    /// ```
    pub fn for_each(filter: ObjectFilter, effects: Vec<Effect>) -> Self {
        use crate::effects::ForEachObject;
        Self::new(ForEachObject::new(filter, effects))
    }

    /// Create a "for each opponent" effect.
    ///
    /// Example: "Deal 3 damage to each opponent."
    /// ```ignore
    /// Effect::for_each_opponent(vec![Effect::deal_damage(3, ChooseSpec::Player(PlayerFilter::IteratedPlayer))])
    /// ```
    ///
    /// Note: This is a convenience wrapper around `for_players(PlayerFilter::Opponent, ...)`.
    pub fn for_each_opponent(effects: Vec<Effect>) -> Self {
        Self::for_players(crate::filter::PlayerFilter::Opponent, effects)
    }

    /// Create an effect that executes for each player matching a filter.
    ///
    /// Sets `ctx.iterated_player` for each iteration, allowing inner effects
    /// to reference the current player via `PlayerFilter::IteratedPlayer`.
    ///
    /// # Examples
    ///
    /// Deal 3 damage to each opponent:
    /// ```ignore
    /// Effect::for_players(PlayerFilter::Opponent, vec![
    ///     Effect::deal_damage(3, ChooseSpec::Player(PlayerFilter::IteratedPlayer)),
    /// ])
    /// ```
    ///
    /// Each player draws a card:
    /// ```ignore
    /// Effect::for_players(PlayerFilter::Any, vec![
    ///     Effect::target_draws(1, PlayerFilter::IteratedPlayer),
    /// ])
    /// ```
    pub fn for_players(filter: PlayerFilter, effects: Vec<Effect>) -> Self {
        use crate::effects::ForPlayersEffect;
        Self::new(ForPlayersEffect::new(filter, effects))
    }

    /// Create an effect that executes for each matching player, starting with the controller.
    pub fn for_players_starting_with_controller(
        filter: PlayerFilter,
        effects: Vec<Effect>,
    ) -> Self {
        use crate::effects::ForPlayersEffect;
        Self::new(ForPlayersEffect::new_starting_with_controller(
            filter, effects,
        ))
    }

    /// Create an effect that executes for each tagged object.
    ///
    /// Sets `ctx.iterated_object` for each iteration, allowing inner effects
    /// to reference the current object.
    ///
    /// Example: "For each creature destroyed this way, its controller loses 1 life."
    /// ```ignore
    /// vec![
    ///     Effect::destroy_all(ObjectFilter::creature()).tag_all("destroyed"),
    ///     Effect::for_each_tagged("destroyed", vec![
    ///         Effect::lose_life_player(1, PlayerFilter::ControllerOf(ObjectRef::Iterated)),
    ///     ]),
    /// ]
    /// ```
    pub fn for_each_tagged(tag: impl Into<TagKey>, effects: Vec<Effect>) -> Self {
        use crate::effects::ForEachTaggedEffect;
        Self::new(ForEachTaggedEffect::new(tag.into(), effects))
    }

    /// Create an effect that groups tagged objects by controller and executes for each.
    ///
    /// Sets `ctx.iterated_player` for each iteration and provides a count via
    /// `Value::TaggedCount`. This enables patterns like "each player creates a
    /// token for each creature they controlled that was destroyed."
    ///
    /// Example: "Destroy all creatures. Their controllers each create a 3/3 Elephant
    /// for each creature they controlled that was destroyed this way."
    /// ```ignore
    /// vec![
    ///     Effect::destroy_all(ObjectFilter::creature()).tag_all("destroyed"),
    ///     Effect::for_each_controller_of_tagged("destroyed", vec![
    ///         Effect::create_tokens_player(
    ///             elephant_token(),
    ///             Value::TaggedCount,
    ///             PlayerFilter::IteratedPlayer,
    ///         ),
    ///     ]),
    /// ]
    /// ```
    pub fn for_each_controller_of_tagged(tag: impl Into<TagKey>, effects: Vec<Effect>) -> Self {
        use crate::effects::ForEachControllerOfTaggedEffect;
        Self::new(ForEachControllerOfTaggedEffect::new(tag.into(), effects))
    }

    /// Execute effects for each player tagged under the given tag.
    ///
    /// Sets `ctx.iterated_player` for each iteration, allowing inner effects
    /// to reference the current player via `PlayerFilter::IteratedPlayer`.
    ///
    /// # Arguments
    ///
    /// * `tag` - The tag name to iterate over (e.g., "voted_with_you")
    /// * `effects` - Effects to execute for each tagged player
    ///
    /// # Example
    ///
    /// ```ignore
    /// // Each opponent who voted with you may scry 2
    /// Effect::for_each_tagged_player("voted_with_you", vec![
    ///     Effect::may_player(PlayerFilter::IteratedPlayer, vec![Effect::scry(2)]),
    /// ])
    /// ```
    pub fn for_each_tagged_player(tag: impl Into<TagKey>, effects: Vec<Effect>) -> Self {
        use crate::effects::ForEachTaggedPlayerEffect;
        Self::new(ForEachTaggedPlayerEffect::new(tag.into(), effects))
    }

    /// Create an effect that prompts a player to choose objects and tags them.
    ///
    /// This enables interactive sacrifice patterns and cost effects:
    /// - "Sacrifice a creature" → choose_objects + sacrifice
    /// - "Choose a creature an opponent controls" → choose_objects for later reference
    ///
    /// The chosen objects are stored under the given tag and can be referenced by
    /// subsequent effects using `ChooseSpec::tagged("tag_name")`.
    ///
    /// Example: "Sacrifice a creature" as composed effects:
    /// ```ignore
    /// vec![
    ///     Effect::choose_objects(
    ///         ObjectFilter::creature().you_control(),
    ///         1,
    ///         PlayerFilter::You,
    ///         "sacrificed",
    ///     ),
    ///     Effect::sacrifice(ChooseSpec::tagged("sacrificed")),
    /// ]
    /// ```
    pub fn choose_objects(
        filter: ObjectFilter,
        count: impl Into<ChoiceCount>,
        chooser: PlayerFilter,
        tag: impl Into<TagKey>,
    ) -> Self {
        use crate::effects::ChooseObjectsEffect;
        Self::new(ChooseObjectsEffect::new(filter, count, chooser, tag.into()))
    }

    /// Choose one spell cast this turn matching a historical filter and tag its snapshot.
    pub fn choose_spell_cast_history(
        chooser: PlayerFilter,
        cast_by: PlayerFilter,
        filter: ObjectFilter,
        tag: impl Into<TagKey>,
    ) -> Self {
        use crate::effects::ChooseSpellCastHistoryEffect;
        Self::new(ChooseSpellCastHistoryEffect::new(
            chooser,
            cast_by,
            filter,
            tag.into(),
        ))
    }

    /// Choose a card name and tag it for later same-name references.
    pub fn choose_card_name(
        chooser: PlayerFilter,
        filter: Option<crate::target::ObjectFilter>,
        tag: impl Into<TagKey>,
    ) -> Self {
        use crate::effects::ChooseCardNameEffect;
        Self::new(ChooseCardNameEffect::new(chooser, filter, tag))
    }

    /// Choose a player and tag that choice for later reference.
    pub fn choose_player(
        chooser: PlayerFilter,
        filter: PlayerFilter,
        tag: impl Into<TagKey>,
    ) -> Self {
        use crate::effects::ChoosePlayerEffect;
        Self::new(ChoosePlayerEffect::new(chooser, filter, tag))
    }

    /// Choose a color and store it on the source object for later effects.
    pub fn choose_color(chooser: PlayerFilter) -> Self {
        use crate::effects::ChooseColorEffect;
        Self::new(ChooseColorEffect::new(chooser))
    }

    /// Choose a card type and store it on the source object for later effects.
    pub fn choose_card_type(chooser: PlayerFilter, options: Vec<crate::types::CardType>) -> Self {
        use crate::effects::ChooseCardTypeEffect;
        Self::new(ChooseCardTypeEffect::new(chooser, options))
    }

    /// Choose one named option and store it on the source object for later effects.
    pub fn choose_named_option(chooser: PlayerFilter, options: Vec<String>) -> Self {
        use crate::effects::ChooseNamedOptionEffect;
        Self::new(ChooseNamedOptionEffect::new(chooser, options))
    }

    /// Choose a creature type and store it on the source object for later effects.
    pub fn choose_creature_type(
        chooser: PlayerFilter,
        excluded_subtypes: Vec<crate::types::Subtype>,
    ) -> Self {
        use crate::effects::ChooseCreatureTypeEffect;
        Self::new(ChooseCreatureTypeEffect::new(chooser, excluded_subtypes))
    }

    pub fn choose_subtype_type(chooser: PlayerFilter, family: crate::types::SubtypeFamily) -> Self {
        use crate::effects::ChooseCreatureTypeEffect;
        Self::new(ChooseCreatureTypeEffect::for_family(chooser, family))
    }

    /// Create a conditional effect based on game state.
    ///
    /// Example: "If you control a creature, draw a card. Otherwise, gain 3 life."
    /// ```ignore
    /// Effect::conditional(
    ///     Condition::YouControl(ObjectFilter::creature()),
    ///     vec![Effect::draw(1)],
    ///     vec![Effect::gain_life(3)],
    /// )
    /// ```
    pub fn conditional(condition: Condition, if_true: Vec<Effect>, if_false: Vec<Effect>) -> Self {
        use crate::effects::ConditionalEffect;
        Self::new(ConditionalEffect::new(condition, if_true, if_false))
    }

    /// Create a conditional effect with only a true branch.
    ///
    /// Example: "If you control a creature, draw a card."
    /// ```ignore
    /// Effect::conditional_only(Condition::YouControl(ObjectFilter::creature()), vec![Effect::draw(1)])
    /// ```
    pub fn conditional_only(condition: Condition, if_true: Vec<Effect>) -> Self {
        use crate::effects::ConditionalEffect;
        Self::new(ConditionalEffect::if_only(condition, if_true))
    }

    /// Create a "choose one" modal effect.
    ///
    /// Example: Modal spell with two options.
    /// ```ignore
    /// Effect::choose_one(vec![
    ///     EffectMode { description: "Draw 2 cards".to_string(), effects: vec![Effect::draw(2)] },
    ///     EffectMode { description: "Gain 5 life".to_string(), effects: vec![Effect::gain_life(5)] },
    /// ])
    /// ```
    pub fn choose_one(modes: Vec<EffectMode>) -> Self {
        use crate::effects::ChooseModeEffect;
        Self::new(ChooseModeEffect::choose_one(modes))
    }

    /// Create a villainous choice where the specified player chooses one mode during resolution.
    pub fn villainous_choice(
        player: PlayerFilter,
        player_surface: Option<String>,
        modes: Vec<EffectMode>,
    ) -> Self {
        use crate::effects::VillainousChoiceEffect;
        let mut effect = VillainousChoiceEffect::new(player, modes);
        if let Some(surface) = player_surface {
            effect = effect.with_player_surface(surface);
        }
        Self::new(effect)
    }

    /// Create a "choose exactly N" modal effect.
    ///
    /// Example: "Choose two modes."
    /// ```ignore
    /// Effect::choose_exactly(2, modes)
    /// ```
    pub fn choose_exactly(count: impl Into<Value>, modes: Vec<EffectMode>) -> Self {
        use crate::effects::ChooseModeEffect;
        Self::new(ChooseModeEffect::choose_exactly(count, modes))
    }

    /// Create a "choose exactly N" modal effect that allows choosing the same mode more than once.
    pub fn choose_exactly_allow_repeated_modes(
        count: impl Into<Value>,
        modes: Vec<EffectMode>,
    ) -> Self {
        use crate::effects::ChooseModeEffect;
        Self::new(ChooseModeEffect::choose_exactly(count, modes).with_repeated_modes())
    }

    /// Create a "choose up to N" modal effect.
    ///
    /// Example: "Choose one or both modes."
    /// ```ignore
    /// Effect::choose_up_to(2, 1, modes) // min 1, max 2
    /// ```
    pub fn choose_up_to(
        max: impl Into<Value>,
        min: impl Into<Value>,
        modes: Vec<EffectMode>,
    ) -> Self {
        use crate::effects::ChooseModeEffect;
        Self::new(ChooseModeEffect::choose_up_to(max, min, modes))
    }

    /// Convenience: "You may X. If you do, Y."
    ///
    /// This is such a common pattern that it deserves a helper.
    /// Equivalent to: `WithId(0, May(effect))` + `If(0, Happened, then)`
    ///
    /// Example: "You may draw a card. If you do, discard a card."
    /// ```ignore
    /// Effect::may_if_do(
    ///     0,
    ///     Effect::draw(1),
    ///     vec![Effect::discard(1)],
    /// )
    /// ```
    pub fn may_if_do(id: u32, effect: Effect, then: Vec<Effect>) -> Vec<Effect> {
        vec![
            Self::with_id(id, Self::may_single(effect)),
            Self::if_then(EffectId(id), EffectPredicate::Happened, then),
        ]
    }

    /// Convenience: "X. If you do, Y."
    ///
    /// For non-optional effects with conditional follow-up.
    ///
    /// Example: "Sacrifice a creature. If you do, draw two cards."
    /// ```ignore
    /// Effect::do_if_do(
    ///     0,
    ///     Effect::sacrifice(ObjectFilter::creature(), 1),
    ///     vec![Effect::draw(2)],
    /// )
    /// ```
    pub fn do_if_do(id: u32, effect: Effect, then: Vec<Effect>) -> Vec<Effect> {
        vec![
            Self::with_id(id, effect),
            Self::if_then(EffectId(id), EffectPredicate::Happened, then),
        ]
    }

    // === Player/Game State Effects ===

    /// Create a "lose the game" effect for the controller.
    pub fn lose_the_game() -> Self {
        use crate::effects::LoseTheGameEffect;
        Self::new(LoseTheGameEffect::you())
    }

    /// Create a "lose the game" effect for a specific player.
    pub fn lose_the_game_player(player: PlayerFilter) -> Self {
        use crate::effects::LoseTheGameEffect;
        Self::new(LoseTheGameEffect::new(player))
    }

    /// Create a "win the game" effect for the controller.
    pub fn win_the_game() -> Self {
        use crate::effects::WinTheGameEffect;
        Self::new(WinTheGameEffect::you())
    }

    /// Create a "win the game" effect for a specific player.
    pub fn win_the_game_player(player: PlayerFilter) -> Self {
        use crate::effects::WinTheGameEffect;
        Self::new(WinTheGameEffect::new(player))
    }

    /// Create an effect that states that the game is a draw.
    pub fn draw_the_game() -> Self {
        Self::new(crate::effects::DrawTheGameEffect)
    }

    /// Create an "extra turn" effect for the controller.
    pub fn extra_turn() -> Self {
        use crate::effects::ExtraTurnEffect;
        Self::new(ExtraTurnEffect::you())
    }

    /// Create an "extra turn" effect for a specific player.
    pub fn extra_turn_player(player: PlayerFilter) -> Self {
        use crate::effects::ExtraTurnEffect;
        Self::new(ExtraTurnEffect::new(player))
    }

    /// Create an extra-turn effect that happens after the player's next turn.
    pub fn extra_turn_after_next_turn_player(player: PlayerFilter) -> Self {
        use crate::effects::ExtraTurnAfterNextTurnEffect;
        Self::new(ExtraTurnAfterNextTurnEffect::new(player))
    }

    /// Create a "skip turn" effect for the controller.
    pub fn skip_turn() -> Self {
        use crate::effects::SkipTurnEffect;
        Self::new(SkipTurnEffect::you())
    }

    /// Create an "end turn" effect for the controller.
    pub fn end_turn() -> Self {
        use crate::effects::EndTurnEffect;
        Self::new(EndTurnEffect::new(PlayerFilter::You))
    }

    /// Create an "end turn" effect for a specific player.
    pub fn end_turn_player(player: PlayerFilter) -> Self {
        use crate::effects::EndTurnEffect;
        Self::new(EndTurnEffect::new(player))
    }

    /// Create an "end the combat phase" effect.
    pub fn end_combat_phase() -> Self {
        Self::new(crate::effects::EndCombatPhaseEffect::new())
    }

    /// Create a "skip turn" effect for a specific player.
    pub fn skip_turn_player(player: PlayerFilter) -> Self {
        use crate::effects::SkipTurnEffect;
        Self::new(SkipTurnEffect::new(player))
    }

    /// Create a "skip all combat phases of next turn" effect for the controller.
    pub fn skip_combat_phases() -> Self {
        use crate::effects::SkipCombatPhasesEffect;
        Self::new(SkipCombatPhasesEffect::you())
    }

    /// Create a "skip all combat phases of next turn" effect for a specific player.
    pub fn skip_combat_phases_player(player: PlayerFilter) -> Self {
        use crate::effects::SkipCombatPhasesEffect;
        Self::new(SkipCombatPhasesEffect::new(player))
    }

    /// Create a "skip next combat phase this turn" effect for the controller.
    pub fn skip_next_combat_phase_this_turn() -> Self {
        use crate::effects::SkipNextCombatPhaseThisTurnEffect;
        Self::new(SkipNextCombatPhaseThisTurnEffect::you())
    }

    /// Create a "skip next combat phase this turn" effect for a specific player.
    pub fn skip_next_combat_phase_this_turn_player(player: PlayerFilter) -> Self {
        use crate::effects::SkipNextCombatPhaseThisTurnEffect;
        Self::new(SkipNextCombatPhaseThisTurnEffect::new(player))
    }

    /// Create a "skip next draw step" effect for the controller.
    pub fn skip_draw_step() -> Self {
        use crate::effects::SkipDrawStepEffect;
        Self::new(SkipDrawStepEffect::you())
    }

    /// Create a "skip next draw step" effect for a specific player.
    pub fn skip_draw_step_player(player: PlayerFilter) -> Self {
        use crate::effects::SkipDrawStepEffect;
        Self::new(SkipDrawStepEffect::new(player))
    }

    // === Control Effects ===

    /// Create a "gain control" effect with a specific duration.
    pub fn gain_control_with_duration(target: ChooseSpec, duration: Until) -> Self {
        use crate::effects::GainControlEffect;
        Self::new(GainControlEffect::new(target, duration))
    }

    /// Create an "exchange control" effect between two permanents.
    pub fn exchange_control(permanent1: ChooseSpec, permanent2: ChooseSpec) -> Self {
        use crate::effects::ExchangeControlEffect;
        Self::new(ExchangeControlEffect::new(permanent1, permanent2))
    }

    /// Create a "control player" effect with explicit timing.
    pub fn control_player(
        player: PlayerFilter,
        start: crate::game_state::PlayerControlStart,
        duration: crate::game_state::PlayerControlDuration,
    ) -> Self {
        use crate::effects::ControlPlayerEffect;
        Self::new(ControlPlayerEffect::new(player, start, duration))
    }

    /// Create a "control player until end of turn" effect.
    pub fn control_player_until_end_of_turn(player: PlayerFilter) -> Self {
        use crate::effects::ControlPlayerEffect;
        Self::new(ControlPlayerEffect::until_end_of_turn(player))
    }

    /// Create a "control player during their next turn" effect.
    pub fn control_player_next_turn(player: PlayerFilter) -> Self {
        use crate::effects::ControlPlayerEffect;
        Self::new(ControlPlayerEffect::during_next_turn(player))
    }

    /// Create an effect that lets you choose attackers and/or blockers this turn.
    pub fn control_combat_choices_this_turn(attackers: bool, blockers: bool) -> Self {
        use crate::effects::ControlCombatChoicesThisTurnEffect;
        Self::new(ControlCombatChoicesThisTurnEffect::new(attackers, blockers))
    }

    /// Create an effect that lets you choose attackers and/or blockers this combat.
    pub fn control_combat_choices_this_combat(attackers: bool, blockers: bool) -> Self {
        use crate::effects::ControlCombatChoicesThisTurnEffect;
        Self::new(ControlCombatChoicesThisTurnEffect::new_with_surface(
            attackers, blockers, true,
        ))
    }

    // === Card Manipulation Effects ===

    /// Create a "discard" effect.
    pub fn discard(count: impl Into<Value>) -> Self {
        use crate::effects::DiscardEffect;
        Self::new(DiscardEffect::you(count))
    }

    /// Create a "discard" effect for a specific player.
    pub fn discard_player(count: impl Into<Value>, player: PlayerFilter, random: bool) -> Self {
        Self::discard_player_filtered(count, player, random, None)
    }

    /// Create a "discard" effect for a specific player, optionally restricted
    /// to cards matching an object filter (for example, "discard a creature card").
    pub fn discard_player_filtered(
        count: impl Into<Value>,
        player: PlayerFilter,
        random: bool,
        card_filter: Option<crate::filter::ObjectFilter>,
    ) -> Self {
        use crate::effects::DiscardEffect;
        Self::new(DiscardEffect::new_with_filter(
            count,
            player,
            random,
            card_filter,
        ))
    }

    /// Create a "discard hand" effect.
    pub fn discard_hand() -> Self {
        use crate::effects::DiscardHandEffect;
        Self::new(DiscardHandEffect::you())
    }

    /// Create a "discard hand" effect for a specific player.
    pub fn discard_hand_player(player: PlayerFilter) -> Self {
        use crate::effects::DiscardHandEffect;
        Self::new(DiscardHandEffect::new(player))
    }

    /// Create a "scry" effect.
    pub fn scry(count: impl Into<Value>) -> Self {
        use crate::effects::ScryEffect;
        Self::new(ScryEffect::you(count))
    }

    /// Create a "scry" effect for a specific player.
    pub fn scry_player(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::ScryEffect;
        Self::new(ScryEffect::new(count, player))
    }

    /// Create a "fateseal" effect.
    pub fn fateseal(count: impl Into<Value>) -> Self {
        use crate::effects::FatesealEffect;
        Self::new(FatesealEffect::you(count))
    }

    /// Create a "fateseal" effect for a specific player.
    pub fn fateseal_player(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::FatesealEffect;
        Self::new(FatesealEffect::new(count, player))
    }

    /// Create a "discover N" effect.
    pub fn discover(count: impl Into<Value>) -> Self {
        use crate::effects::DiscoverEffect;
        Self::new(DiscoverEffect::you(count))
    }

    /// Create a "discover N" effect for a specific player.
    pub fn discover_player(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::DiscoverEffect;
        Self::new(DiscoverEffect::new(count, player))
    }

    /// Exile cards from the top of a library until one matches `filter`, let a
    /// player cast it, then put the rest on the bottom in random order.
    pub fn exile_until_match_cast(
        player: PlayerFilter,
        filter: ObjectFilter,
        caster: PlayerFilter,
        without_paying_mana_cost: bool,
    ) -> Self {
        use crate::effects::ExileUntilMatchCastEffect;
        Self::new(ExileUntilMatchCastEffect::new(
            player,
            filter,
            caster,
            without_paying_mana_cost,
        ))
    }

    /// Exile cards from the top of a library until one matches `filter`, then
    /// let a player play that exiled card until end of turn.
    pub fn exile_until_match_grant_play_until_eot(
        player: PlayerFilter,
        filter: ObjectFilter,
        caster: PlayerFilter,
    ) -> Self {
        use crate::effects::ExileUntilMatchGrantPlayEffect;
        Self::new(ExileUntilMatchGrantPlayEffect::new(player, filter, caster))
    }

    /// Exile cards from the top of a library until one matches `filter`.
    pub fn exile_until_match(player: PlayerFilter, filter: ObjectFilter) -> Self {
        use crate::effects::ExileUntilMatchEffect;
        Self::new(ExileUntilMatchEffect::new(player, filter))
    }

    pub fn consult_top_of_library(
        player: PlayerFilter,
        mode: crate::effects::consult_helpers::LibraryConsultMode,
        filter: ObjectFilter,
        stop_rule: crate::effects::ConsultTopOfLibraryStopRule,
        all_tag: impl Into<TagKey>,
        match_tag: impl Into<TagKey>,
    ) -> Self {
        use crate::effects::ConsultTopOfLibraryEffect;
        Self::new(ConsultTopOfLibraryEffect::new(
            player, mode, filter, stop_rule, all_tag, match_tag,
        ))
    }

    pub fn put_tagged_remainder_on_library_bottom(
        tag: impl Into<TagKey>,
        keep_tagged: Option<TagKey>,
        order: crate::effects::consult_helpers::LibraryBottomOrder,
        player: PlayerFilter,
    ) -> Self {
        use crate::effects::PutTaggedRemainderOnLibraryBottomEffect;
        Self::new(PutTaggedRemainderOnLibraryBottomEffect::new(
            tag,
            keep_tagged,
            order,
            player,
        ))
    }

    /// Create a "surveil" effect.
    pub fn surveil(count: impl Into<Value>) -> Self {
        use crate::effects::SurveilEffect;
        Self::new(SurveilEffect::you(count))
    }

    /// Create a "surveil" effect for a specific player.
    pub fn surveil_player(count: impl Into<Value>, player: PlayerFilter) -> Self {
        use crate::effects::SurveilEffect;
        Self::new(SurveilEffect::new(count, player))
    }

    /// Create a "reveal top card" effect, tagging the revealed card.
    pub fn reveal_top(player: PlayerFilter, tag: impl Into<TagKey>) -> Self {
        use crate::effects::RevealTopEffect;
        Self::new(RevealTopEffect::tagged(player, tag))
    }

    /// Create a "look at the top N cards" effect, tagging the viewed cards.
    pub fn look_at_top_cards(
        player: PlayerFilter,
        count: impl Into<Value>,
        tag: impl Into<TagKey>,
    ) -> Self {
        use crate::effects::LookAtTopCardsEffect;
        Self::new(LookAtTopCardsEffect::new(player, count, tag))
    }

    /// Create a "look at objects" effect for objects matched by a filter.
    pub fn look_at_objects(
        filter: ObjectFilter,
        viewer: PlayerFilter,
        subject: PlayerFilter,
    ) -> Self {
        use crate::effects::LookAtObjectsEffect;
        Self::new(LookAtObjectsEffect::new(filter, viewer, subject))
    }

    /// Create a "reveal the top N cards" effect, tagging the revealed cards.
    pub fn reveal_top_cards(
        player: PlayerFilter,
        count: impl Into<Value>,
        tag: impl Into<TagKey>,
    ) -> Self {
        use crate::effects::LookAtTopCardsEffect;
        Self::new(LookAtTopCardsEffect::revealing(player, count, tag))
    }

    /// Rearrange tagged library cards by keeping some on top and putting the
    /// rest on the bottom in random order.
    pub fn rearrange_looked_cards_in_library(
        tag: impl Into<TagKey>,
        chooser: PlayerFilter,
        count: ChoiceCount,
    ) -> Self {
        use crate::effects::RearrangeLookedCardsInLibraryEffect;
        Self::new(RearrangeLookedCardsInLibraryEffect::new(
            tag, chooser, count,
        ))
    }

    /// Create a "search library" effect.
    pub fn search_library(
        filter: ObjectFilter,
        destination: Zone,
        player: PlayerFilter,
        reveal: bool,
    ) -> Self {
        Self::search_library_as(filter, destination, player.clone(), player, reveal)
    }

    /// Create a "search library" effect with an explicit searching player.
    pub fn search_library_as(
        filter: ObjectFilter,
        destination: Zone,
        chooser: PlayerFilter,
        player: PlayerFilter,
        reveal: bool,
    ) -> Self {
        use crate::effects::SearchLibraryEffect;
        Self::new(SearchLibraryEffect::new(
            filter,
            destination,
            chooser,
            player,
            reveal,
        ))
    }

    /// Create a "search library to hand" effect.
    pub fn search_library_to_hand(filter: ObjectFilter, reveal: bool) -> Self {
        use crate::effects::SearchLibraryEffect;
        Self::new(SearchLibraryEffect::to_hand(
            filter,
            PlayerFilter::You,
            reveal,
        ))
    }

    /// Create a multi-slot search that finds several differently constrained cards.
    pub fn search_library_slots_to_hand(
        slots: Vec<crate::effects::SearchLibrarySlot>,
        player: PlayerFilter,
        reveal: bool,
        progress_tag: impl Into<TagKey>,
    ) -> Self {
        use crate::effects::SearchLibrarySlotsEffect;
        Self::new(SearchLibrarySlotsEffect::to_hand(
            slots,
            player,
            reveal,
            progress_tag,
        ))
    }

    /// Grant play from graveyard until end of turn.
    pub fn grant_play_from_graveyard_until_eot(player: PlayerFilter) -> Self {
        Self::grant_by_spec(
            crate::grant::GrantSpec::play_from_graveyard(),
            player,
            crate::grant::GrantDuration::UntilEndOfTurn,
        )
    }

    /// Grant additional land plays for a duration.
    pub fn additional_land_plays(
        count: impl Into<Value>,
        player: PlayerFilter,
        duration: Until,
    ) -> Self {
        use crate::effects::AdditionalLandPlaysEffect;
        Self::new(AdditionalLandPlaysEffect::new(count, player, duration))
    }

    /// Exile cards instead of going to graveyard this turn.
    pub fn exile_instead_of_graveyard_this_turn(player: PlayerFilter) -> Self {
        use crate::effects::ExileInsteadOfGraveyardEffect;
        Self::new(ExileInsteadOfGraveyardEffect::new(player))
    }

    /// Create a "may cast for miracle cost" effect.
    ///
    /// This effect is used by Miracle triggers to present the player with the choice
    /// to cast the spell for its miracle cost.
    ///
    /// Gets the card and owner from the triggering CardsDrawnEvent.
    pub fn may_cast_for_miracle_cost() -> Self {
        use crate::effects::player::MayCastForMiracleCostEffect;
        Self::new(MayCastForMiracleCostEffect::new())
    }

    /// Cast a previously tagged card immediately.
    ///
    /// This is used for one-shot "You may cast it" patterns where a prior
    /// effect tagged the card to be cast.
    pub fn cast_tagged(
        tag: impl Into<crate::tag::TagKey>,
        player: PlayerFilter,
        allow_land: bool,
        as_copy: bool,
        without_paying_mana_cost: bool,
        cost_reduction: Option<crate::mana::ManaCost>,
    ) -> Self {
        use crate::effects::CastTaggedEffect;
        let effect = CastTaggedEffect::new(tag, player);
        let effect = if allow_land {
            effect.allow_land()
        } else {
            effect
        };
        let effect = if as_copy { effect.as_copy() } else { effect };
        let effect = if without_paying_mana_cost {
            effect.without_paying_mana_cost()
        } else {
            effect
        };
        let effect = if let Some(cost_reduction) = cost_reduction {
            effect.cost_reduction(cost_reduction)
        } else {
            effect
        };
        Self::new(effect)
    }

    // === Voting Effects ===

    /// Create a vote effect for council's dilemma and similar mechanics.
    ///
    /// Each player votes for one of the options. After all votes, effects are
    /// executed based on vote counts (once per vote).
    ///
    /// # Arguments
    ///
    /// * `options` - The vote options (e.g., "evidence" -> investigate)
    /// * `controller_extra_votes` - Mandatory extra votes for the controller
    ///
    /// # Example
    ///
    /// Tivit's council's dilemma:
    /// ```ignore
    /// Effect::vote_with_optional_extra(
    ///     vec![
    ///         VoteOption::new("evidence", vec![Effect::investigate()]),
    ///         VoteOption::new("bribery", vec![Effect::create_tokens(treasure_token(), 1)]),
    ///     ],
    ///     0, // Mandatory extra votes
    ///     1, // Optional extra votes ("you may vote an additional time")
    /// )
    /// ```
    pub fn vote(options: Vec<crate::effects::VoteOption>, controller_extra_votes: u32) -> Self {
        use crate::effects::VoteEffect;
        Self::new(VoteEffect::new(options, controller_extra_votes))
    }

    /// Create a vote effect with optional extra votes for the controller.
    pub fn vote_with_optional_extra(
        options: Vec<crate::effects::VoteOption>,
        controller_extra_votes: u32,
        controller_optional_extra_votes: u32,
    ) -> Self {
        use crate::effects::VoteEffect;
        Self::new(VoteEffect::with_optional_extra(
            options,
            controller_extra_votes,
            controller_optional_extra_votes,
        ))
    }

    /// Create an object-vote effect.
    pub fn vote_objects(
        filter: crate::filter::ObjectFilter,
        count: crate::effect::ChoiceCount,
        controller_extra_votes: u32,
    ) -> Self {
        use crate::effects::VoteEffect;
        Self::new(VoteEffect::vote_objects(
            filter,
            count,
            controller_extra_votes,
        ))
    }

    /// Create an object-vote effect with optional extra votes.
    pub fn vote_objects_with_optional_extra(
        filter: crate::filter::ObjectFilter,
        count: crate::effect::ChoiceCount,
        controller_extra_votes: u32,
        controller_optional_extra_votes: u32,
    ) -> Self {
        use crate::effects::VoteEffect;
        Self::new(VoteEffect::vote_objects_with_optional_extra(
            filter,
            count,
            controller_extra_votes,
            controller_optional_extra_votes,
        ))
    }

    /// Create a council's dilemma vote effect (controller may vote an additional time).
    ///
    /// This is a convenience method for the common council's dilemma pattern.
    pub fn councils_dilemma(options: Vec<crate::effects::VoteOption>) -> Self {
        use crate::effects::VoteEffect;
        Self::new(VoteEffect::councils_dilemma(options))
    }

    /// Create a basic vote effect (no extra votes for controller).
    pub fn vote_basic(options: Vec<crate::effects::VoteOption>) -> Self {
        use crate::effects::VoteEffect;
        Self::new(VoteEffect::basic(options))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_clones_preserve_identity_equality() {
        let effect = Effect::draw(2);
        assert_eq!(effect, effect.clone());
        assert_ne!(effect, Effect::draw(2));
    }

    #[test]
    fn test_deal_damage_effect() {
        let effect = Effect::deal_damage(3, ChooseSpec::AnyTarget);
        // Verify it has the expected target spec via the trait method
        assert!(effect.0.get_target_spec().is_some());
        assert!(matches!(
            effect.0.get_target_spec().unwrap(),
            ChooseSpec::AnyTarget
        ));
    }

    #[test]
    fn test_draw_cards_effect() {
        let effect = Effect::draw(2);
        let debug_str = format!("{:?}", effect);
        assert!(debug_str.contains("DrawCardsEffect"));
        assert!(debug_str.contains("Fixed(2)"));
    }

    #[test]
    fn test_complex_effect() {
        // "Draw cards equal to the number of creatures you control"
        let effect = Effect::target_draws(Value::creatures_you_control(), PlayerFilter::You);

        let debug_str = format!("{:?}", effect);
        assert!(debug_str.contains("DrawCardsEffect"));
        assert!(debug_str.contains("Count"));
    }

    #[test]
    fn test_conditional_effect() {
        // "If you control a creature, draw a card. Otherwise, gain 3 life."
        let effect = Effect::conditional(
            Condition::YouControl(ObjectFilter::creature()),
            vec![Effect::draw(1)],
            vec![Effect::gain_life(3)],
        );

        let debug_str = format!("{:?}", effect);
        assert!(debug_str.contains("ConditionalEffect"));
    }

    #[test]
    fn test_pump_spell() {
        // "Target creature gets +3/+3 until end of turn"
        let effect = Effect::pump(3, 3, ChooseSpec::creature(), Until::EndOfTurn);
        let debug_str = format!("{:?}", effect);
        assert!(debug_str.contains("ModifyPowerToughnessEffect"));
    }

    // === OutcomeStatus / OutcomeValue tests ===

    #[test]
    fn test_outcome_value_count() {
        let value = OutcomeValue::Count(3);
        assert!(value.something_happened());
        assert_eq!(value.as_count(), Some(3));
        assert_eq!(value.count_or_zero(), 3);
    }

    #[test]
    fn test_outcome_value_count_zero() {
        let value = OutcomeValue::Count(0);
        assert!(!value.something_happened());
        assert_eq!(value.as_count(), Some(0));
    }

    #[test]
    fn test_outcome_status_resolved() {
        assert!(OutcomeStatus::Succeeded.is_success());
        assert!(!OutcomeStatus::Succeeded.is_failure());
    }

    #[test]
    fn test_outcome_status_declined() {
        assert!(OutcomeStatus::Declined.is_failure());
    }

    #[test]
    fn test_outcome_status_failures() {
        for status in [
            OutcomeStatus::Declined,
            OutcomeStatus::TargetInvalid,
            OutcomeStatus::Prevented,
            OutcomeStatus::Protected,
            OutcomeStatus::Impossible,
        ] {
            assert!(status.is_failure());
        }
    }

    #[test]
    fn test_outcome_status_replaced() {
        assert!(OutcomeStatus::Replaced.is_success());
    }

    #[test]
    fn test_effect_outcome_from_result_captures_execution_fact() {
        let outcome = EffectOutcome::declined();
        assert_eq!(outcome.execution_facts(), &[ExecutionFact::Declined]);
    }

    #[test]
    fn test_effect_outcome_aggregate_preserves_execution_facts() {
        let outcome = EffectOutcome::aggregate(vec![
            EffectOutcome::count(1).with_execution_fact(ExecutionFact::ChosenNumber(1)),
            EffectOutcome::declined(),
        ]);

        assert_eq!(outcome.status, OutcomeStatus::Succeeded);
        assert_eq!(outcome.value, OutcomeValue::None);
        assert_eq!(
            outcome.execution_facts(),
            &[ExecutionFact::ChosenNumber(1), ExecutionFact::Declined]
        );
    }

    #[test]
    fn test_effect_outcome_aggregate_preserves_identical_summary_only() {
        let outcome =
            EffectOutcome::aggregate(vec![EffectOutcome::declined(), EffectOutcome::declined()]);

        assert_eq!(outcome.status, OutcomeStatus::Declined);
        assert_eq!(outcome.value, OutcomeValue::None);
    }

    #[test]
    fn test_effect_outcome_aggregate_summing_counts_sums_homogeneous_counts() {
        let outcome = EffectOutcome::aggregate_summing_counts(vec![
            EffectOutcome::count(1),
            EffectOutcome::count(2),
            EffectOutcome::count(0),
        ]);

        assert_eq!(outcome.status, OutcomeStatus::Succeeded);
        assert_eq!(outcome.value, OutcomeValue::Count(3));
    }

    #[test]
    fn summing_counts_keeps_successful_quantities_with_canceled_zero_siblings() {
        for status in [OutcomeStatus::Prevented, OutcomeStatus::Replaced] {
            let mut canceled = EffectOutcome::count(0).with_event(
                crate::triggers::TriggerEvent::new_with_provenance(
                    crate::events::LifeGainEvent::new(PlayerId::from_index(0), 1),
                    crate::provenance::ProvNodeId::default(),
                ),
            );
            canceled.status = status;
            let outcome = EffectOutcome::aggregate_summing_counts([
                EffectOutcome::count(2),
                canceled.clone(),
                EffectOutcome::count(3),
            ]);
            assert_eq!(outcome.status, OutcomeStatus::Succeeded);
            assert_eq!(outcome.count_or_zero(), 5);
            assert_eq!(outcome.events, canceled.events);
            let only_canceled = EffectOutcome::aggregate_summing_counts([canceled]);
            assert_eq!(only_canceled.status, status);
            assert_eq!(only_canceled.count_or_zero(), 0);
        }
    }

    #[test]
    fn test_effect_outcome_aggregate_summing_counts_keeps_mixed_results_conservative() {
        let outcome = EffectOutcome::aggregate_summing_counts(vec![
            EffectOutcome::count(1),
            EffectOutcome::declined(),
        ]);

        assert_eq!(outcome.status, OutcomeStatus::Succeeded);
        assert_eq!(outcome.value, OutcomeValue::None);
    }

    // === EffectPredicate tests ===

    #[test]
    fn test_predicate_succeeded() {
        let pred = EffectPredicate::Succeeded;
        assert!(pred.evaluate_outcome(&EffectOutcome::count(0)));
        assert!(pred.evaluate_outcome(&EffectOutcome::resolved()));
        assert!(!pred.evaluate_outcome(&EffectOutcome::declined()));
        assert!(!pred.evaluate_outcome(&EffectOutcome::target_invalid()));
    }

    #[test]
    fn test_predicate_happened() {
        let pred = EffectPredicate::Happened;
        assert!(pred.evaluate_outcome(&EffectOutcome::count(1)));
        assert!(!pred.evaluate_outcome(&EffectOutcome::count(0)));
        assert!(pred.evaluate_outcome(&EffectOutcome::resolved()));
        assert!(!pred.evaluate_outcome(&EffectOutcome::declined()));
    }

    #[test]
    fn test_predicate_did_not_happen() {
        let pred = EffectPredicate::DidNotHappen;
        assert!(!pred.evaluate_outcome(&EffectOutcome::count(1)));
        assert!(pred.evaluate_outcome(&EffectOutcome::count(0)));
        assert!(!pred.evaluate_outcome(&EffectOutcome::resolved()));
        assert!(pred.evaluate_outcome(&EffectOutcome::declined()));
    }

    #[test]
    fn test_predicate_value_comparison() {
        let pred = EffectPredicate::Value(Comparison::GreaterThan(2));
        assert!(pred.evaluate_outcome(&EffectOutcome::count(3)));
        assert!(!pred.evaluate_outcome(&EffectOutcome::count(2)));
        assert!(!pred.evaluate_outcome(&EffectOutcome::count(1)));
        assert!(!pred.evaluate_outcome(&EffectOutcome::resolved())); // Not a count
    }

    #[test]
    fn test_predicate_chosen_vs_declined() {
        let chosen = EffectPredicate::Chosen;
        let declined = EffectPredicate::WasDeclined;

        assert!(chosen.evaluate_outcome(&EffectOutcome::count(1)));
        assert!(chosen.evaluate_outcome(&EffectOutcome::resolved()));
        assert!(!chosen.evaluate_outcome(&EffectOutcome::declined()));

        assert!(!declined.evaluate_outcome(&EffectOutcome::count(1)));
        assert!(declined.evaluate_outcome(&EffectOutcome::declined()));
    }

    #[test]
    fn test_predicate_happened_uses_events_from_outcome() {
        let outcome = EffectOutcome::with_details(
            OutcomeStatus::Succeeded,
            OutcomeValue::Count(0),
            vec![crate::events::RawEvent::new_with_provenance(
                crate::events::TapEvent {
                    permanent: ObjectId::from_raw(1),
                },
                crate::provenance::ProvNodeId::default(),
            )],
            Vec::new(),
        );

        assert!(EffectPredicate::Happened.evaluate_outcome(&outcome));
        assert!(!EffectPredicate::DidNotHappen.evaluate_outcome(&outcome));
    }

    #[test]
    fn test_predicate_declined_uses_execution_facts_from_outcome() {
        let outcome = EffectOutcome::with_details(
            OutcomeStatus::Succeeded,
            OutcomeValue::None,
            Vec::new(),
            vec![ExecutionFact::Declined],
        );

        assert!(EffectPredicate::WasDeclined.evaluate_outcome(&outcome));
        assert!(!EffectPredicate::Chosen.evaluate_outcome(&outcome));
        assert!(!EffectPredicate::Happened.evaluate_outcome(&outcome));
    }

    #[test]
    fn test_predicate_terminal_decline_wins_over_events_from_earlier_steps() {
        let outcome = EffectOutcome::with_details(
            OutcomeStatus::Declined,
            OutcomeValue::None,
            vec![crate::events::RawEvent::new_with_provenance(
                crate::events::TapEvent {
                    permanent: ObjectId::from_raw(1),
                },
                crate::provenance::ProvNodeId::default(),
            )],
            vec![ExecutionFact::Declined],
        );

        assert!(!EffectPredicate::Happened.evaluate_outcome(&outcome));
        assert!(EffectPredicate::DidNotHappen.evaluate_outcome(&outcome));
    }

    #[test]
    fn dealt_damage_to_player_predicate_checks_damage_events() {
        let source = ObjectId::from_raw(1);
        let player = PlayerId::from_index(1);
        let player_damage =
            EffectOutcome::resolved().with_event(crate::events::RawEvent::new_with_provenance(
                crate::events::DamageEvent::with_cause(
                    source,
                    crate::events::DamageTarget::Player(player),
                    2,
                    false,
                    crate::events::EventCause::effect(),
                ),
                crate::provenance::ProvNodeId::default(),
            ));
        let object_damage =
            EffectOutcome::resolved().with_event(crate::events::RawEvent::new_with_provenance(
                crate::events::DamageEvent::with_cause(
                    source,
                    crate::events::DamageTarget::Object(ObjectId::from_raw(2)),
                    2,
                    false,
                    crate::events::EventCause::effect(),
                ),
                crate::provenance::ProvNodeId::default(),
            ));

        assert!(EffectPredicate::DealtDamageToPlayer.evaluate_outcome(&player_damage));
        assert!(!EffectPredicate::DealtDamageToPlayer.evaluate_outcome(&object_damage));
    }

    #[test]
    fn test_predicate_searched_library_uses_search_event_even_without_a_find() {
        fn memory_in_zone(zone: Zone) -> ObjectSnapshot {
            let object_id = ObjectId::from_raw(1);
            {
                let mut snapshot = crate::snapshot::ObjectSnapshot::public_placeholder(
                    object_id,
                    StableId::from(object_id),
                    PlayerId::from_index(0),
                    PlayerId::from_index(0),
                    zone,
                );
                snapshot.name = "Test Card".to_string();
                snapshot.power = None;
                snapshot.toughness = None;
                snapshot.linked_face_mana_value = Some((1) as u32);
                snapshot.card_types = vec![CardType::Creature];
                snapshot.colors = ColorSet::COLORLESS;
                snapshot.subtypes = Vec::new();
                snapshot.is_token = false;
                snapshot
            }
        }

        let library_choice = EffectOutcome::resolved()
            .with_chosen_object_memory(vec![memory_in_zone(Zone::Library)]);
        let graveyard_choice = EffectOutcome::resolved()
            .with_chosen_object_memory(vec![memory_in_zone(Zone::Graveyard)]);

        assert!(!EffectPredicate::SearchedLibrary.evaluate_outcome(&library_choice));
        assert!(!EffectPredicate::SearchedLibrary.evaluate_outcome(&graveyard_choice));
        let search = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::SearchLibraryEvent::new(
                PlayerId::from_index(0),
                Some(PlayerId::from_index(0)),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(
            EffectPredicate::SearchedLibrary
                .evaluate_outcome(&EffectOutcome::count(0).with_event(search.clone()))
        );
        assert!(
            EffectPredicate::SearchedLibrary.evaluate_outcome(&graveyard_choice.with_event(search))
        );
        assert!(!EffectPredicate::SearchedLibrary.evaluate_outcome(&EffectOutcome::resolved()));
    }

    #[test]
    fn affected_object_card_type_predicate_handles_negation() {
        let memory = {
            let mut snapshot = crate::snapshot::ObjectSnapshot::public_placeholder(
                ObjectId::from_raw(41),
                crate::ids::StableId::from_raw(41),
                PlayerId::from_index(0),
                PlayerId::from_index(0),
                Zone::Exile,
            );
            snapshot.name = "Test Creature".to_string();
            snapshot.power = None;
            snapshot.toughness = None;
            snapshot.linked_face_mana_value = Some((3) as u32);
            snapshot.card_types = vec![CardType::Creature];
            snapshot.colors = ColorSet::COLORLESS;
            snapshot.subtypes = Vec::new();
            snapshot.is_token = false;
            snapshot
        };
        let outcome = EffectOutcome::resolved().with_affected_object_memory(vec![memory]);
        assert!(
            EffectPredicate::AffectedObjectMatchesCardType {
                card_type: CardType::Land,
                negated: true,
            }
            .evaluate_outcome(&outcome)
        );
        assert!(
            !EffectPredicate::AffectedObjectMatchesCardType {
                card_type: CardType::Land,
                negated: false,
            }
            .evaluate_outcome(&outcome)
        );
    }

    #[test]
    fn test_effect_outcome_output_objects_prefers_summary_then_facts() {
        let summary = EffectOutcome::with_objects(vec![ObjectId::from_raw(1)]);
        assert_eq!(summary.output_objects(), &[ObjectId::from_raw(1)]);

        let result = EffectOutcome::count(1).with_result_objects(vec![ObjectId::from_raw(2)]);
        assert_eq!(result.output_objects(), &[ObjectId::from_raw(2)]);

        let chosen = EffectOutcome::resolved()
            .with_execution_fact(ExecutionFact::ChosenObjects(vec![ObjectId::from_raw(3)]));
        assert_eq!(chosen.output_objects(), &[ObjectId::from_raw(3)]);

        let affected = EffectOutcome::resolved()
            .with_execution_fact(ExecutionFact::AffectedObjects(vec![ObjectId::from_raw(4)]));
        assert_eq!(affected.first_output_object(), Some(ObjectId::from_raw(4)));

        let aggregate = EffectOutcome::aggregate_summing_counts([
            EffectOutcome::count(1).with_result_objects(vec![ObjectId::from_raw(5)]),
            EffectOutcome::count(1).with_result_objects(vec![ObjectId::from_raw(6)]),
        ]);
        assert_eq!(aggregate.value, OutcomeValue::Count(2));
        assert_eq!(
            aggregate.result_objects(),
            Some([ObjectId::from_raw(5), ObjectId::from_raw(6)].as_slice())
        );
    }

    #[test]
    fn test_effect_outcome_total_marker_changes_reads_events() {
        let outcome =
            EffectOutcome::resolved().with_event(crate::events::RawEvent::new_with_provenance(
                crate::events::MarkersChangedEvent::added(
                    crate::object::CounterType::PlusOnePlusOne,
                    ObjectId::from_raw(7),
                    2,
                    None,
                    None,
                ),
                crate::provenance::ProvNodeId::default(),
            ));

        assert!(outcome.has_marker_change(|event| {
            event.is_added() && event.object() == Some(ObjectId::from_raw(7))
        }));
        assert_eq!(outcome.total_marker_changes(|event| event.is_added()), 2);
    }

    // === Comparison tests ===

    #[test]
    fn test_comparison_operations() {
        assert!(Comparison::GreaterThan(5).evaluate(6));
        assert!(!Comparison::GreaterThan(5).evaluate(5));

        assert!(Comparison::GreaterThanOrEqual(5).evaluate(5));
        assert!(Comparison::GreaterThanOrEqual(5).evaluate(6));
        assert!(!Comparison::GreaterThanOrEqual(5).evaluate(4));

        assert!(Comparison::Equal(5).evaluate(5));
        assert!(!Comparison::Equal(5).evaluate(4));

        assert!(Comparison::LessThan(5).evaluate(4));
        assert!(!Comparison::LessThan(5).evaluate(5));

        assert!(Comparison::LessThanOrEqual(5).evaluate(5));
        assert!(Comparison::LessThanOrEqual(5).evaluate(4));

        assert!(Comparison::NotEqual(5).evaluate(4));
        assert!(!Comparison::NotEqual(5).evaluate(5));
    }

    // === Effect composition tests ===

    #[test]
    fn test_effect_with_id() {
        let effect = Effect::with_id(0, Effect::draw(1));
        let debug_str = format!("{:?}", effect);
        assert!(debug_str.contains("WithIdEffect"));
    }

    #[test]
    fn test_effect_may() {
        let effect = Effect::may_single(Effect::draw(1));
        let debug_str = format!("{:?}", effect);
        assert!(debug_str.contains("MayEffect"));
    }

    #[test]
    fn test_effect_if_then() {
        let effect = Effect::if_then(
            EffectId(0),
            EffectPredicate::Happened,
            vec![Effect::draw(2)],
        );
        let debug_str = format!("{:?}", effect);
        assert!(debug_str.contains("IfEffect"));
    }

    #[test]
    fn test_effect_may_if_do() {
        // "You may draw a card. If you do, discard a card."
        let effects = Effect::may_if_do(0, Effect::draw(1), vec![Effect::discard(1)]);

        assert_eq!(effects.len(), 2);

        // First effect should be WithIdEffect(MayEffect)
        let debug_str_0 = format!("{:?}", &effects[0]);
        assert!(debug_str_0.contains("WithIdEffect"));
        assert!(debug_str_0.contains("MayEffect"));

        // Second effect should be IfEffect
        let debug_str_1 = format!("{:?}", &effects[1]);
        assert!(debug_str_1.contains("IfEffect"));
    }

    #[test]
    fn test_effect_do_if_do() {
        // "Sacrifice a creature. If you do, draw two cards."
        let effects = Effect::do_if_do(
            0,
            Effect::sacrifice(ObjectFilter::creature(), 1),
            vec![Effect::draw(2)],
        );

        assert_eq!(effects.len(), 2);

        // First effect should be WithIdEffect(sacrifice)
        let debug_str_0 = format!("{:?}", &effects[0]);
        assert!(debug_str_0.contains("WithIdEffect"));

        // Second effect should be IfEffect
        let debug_str_1 = format!("{:?}", &effects[1]);
        assert!(debug_str_1.contains("IfEffect"));
    }

    #[test]
    fn test_value_effect_value() {
        // "Draw cards equal to the damage dealt"
        let value = Value::EffectValue(EffectId(0));
        assert!(matches!(value, Value::EffectValue(EffectId(0))));
    }
}

#[cfg(test)]
mod accepted_optional_result_tests {
    use super::*;
    #[test]
    fn accepted_zero_result_satisfies_if_you_do_but_terminal_failure_does_not() {
        let accepted = EffectOutcome::count(0).with_execution_fact(ExecutionFact::Accepted);
        assert!(EffectPredicate::Happened.evaluate_outcome(&accepted));
        assert!(!EffectPredicate::DidNotHappen.evaluate_outcome(&accepted));
        let impossible = accepted.with_execution_fact(ExecutionFact::Impossible);
        assert!(!EffectPredicate::Happened.evaluate_outcome(&impossible));
        assert!(!EffectPredicate::Happened.evaluate_outcome(&EffectOutcome::declined()));
    }
}

#[cfg(test)]
mod replacement_instruction_result_contract_tests {
    use super::*;
    fn auxiliary(id: ObjectId) -> EffectOutcome {
        EffectOutcome::count(7)
            .with_affected_objects(vec![id])
            .with_event(crate::events::RawEvent::new_with_provenance(
                crate::events::MarkersChangedEvent::added(
                    crate::object::CounterType::PlusOnePlusOne,
                    id,
                    2,
                    None,
                    None,
                ),
                crate::provenance::ProvNodeId::default(),
            ))
    }
    #[test]
    fn replacement_observations_preserve_original_count_objects_and_events() {
        let original = ObjectId::from_raw(901);
        let payload = ObjectId::from_raw(902);
        let outcome = EffectOutcome::aggregate_replacement_outcomes(
            EffectOutcome::count(1).with_affected_objects(vec![original]),
            [auxiliary(payload)],
        );
        assert_eq!(outcome.value, OutcomeValue::Count(1));
        assert_eq!(outcome.affected_objects(), Some([original].as_slice()));
        assert_eq!(outcome.total_marker_changes(|event| event.is_added()), 2);
        assert!(outcome.execution_facts.iter().any(|fact| matches!(fact,
            ExecutionFact::AffectedObjects(ids) if ids.contains(&payload))));
    }
    #[test]
    fn composed_plain_siblings_keep_their_original_results_without_auxiliary_objects() {
        let first = ObjectId::from_raw(911);
        let second = ObjectId::from_raw(912);
        let payload = ObjectId::from_raw(913);
        let replaced = EffectOutcome::aggregate_replacement_outcomes(
            EffectOutcome::count(1).with_result_objects(vec![first]),
            [auxiliary(payload)],
        );
        let combined = EffectOutcome::aggregate_summing_counts([
            replaced,
            EffectOutcome::count(1).with_result_objects(vec![second]),
        ]);
        assert_eq!(combined.value, OutcomeValue::Count(2));
        assert_eq!(combined.result_objects(), Some([first, second].as_slice()));
        assert_eq!(combined.affected_objects(), None);
        assert_eq!(combined.events.len(), 1);
        assert!(combined.instruction_result().instruction_result.is_none());
    }
    #[test]
    fn replaced_empty_instruction_does_not_report_payload_objects_as_its_output() {
        let payload = ObjectId::from_raw(921);
        let outcome = EffectOutcome::aggregate_replacement_outcomes(
            EffectOutcome::count(0),
            [auxiliary(payload)],
        );
        assert_eq!(outcome.value, OutcomeValue::Count(0));
        assert!(outcome.output_objects().is_empty());
        assert_eq!(outcome.affected_objects(), None);
        assert_eq!(outcome.events.len(), 1);
    }
    #[cfg(feature = "serialization")]
    #[test]
    fn older_serialized_outcomes_default_to_no_primary_annotation() {
        let original = EffectOutcome::count(2).with_result_objects(vec![ObjectId::from_raw(931)]);
        let value = serde_json::to_value(&original).unwrap();
        assert!(value.get("instruction_result").is_none());
        let restored: EffectOutcome = serde_json::from_value(value).unwrap();
        assert_eq!(restored, original);
        let annotated = EffectOutcome::aggregate_replacement_outcomes(
            original,
            [auxiliary(ObjectId::from_raw(932))],
        );
        let restored: EffectOutcome =
            serde_json::from_value(serde_json::to_value(&annotated).unwrap()).unwrap();
        assert_eq!(
            restored.instruction_result(),
            annotated.instruction_result()
        );
        assert_eq!(restored.result_objects(), annotated.result_objects());
    }
}

#[cfg(test)]
mod replacement_instruction_predicate_contract_tests {
    use super::*;
    #[test]
    fn prevented_auxiliary_action_does_not_cancel_original_happened_predicate() {
        let outcome = EffectOutcome::aggregate_replacement_outcomes(
            EffectOutcome::count(1),
            [EffectOutcome::prevented()],
        );
        assert_eq!(outcome.value, OutcomeValue::Count(1));
        assert!(outcome.execution_facts.contains(&ExecutionFact::Prevented));
        assert!(EffectPredicate::Happened.evaluate_outcome(&outcome));
        assert!(!EffectPredicate::DidNotHappen.evaluate_outcome(&outcome));
    }
    #[test]
    fn accepted_auxiliary_action_does_not_accept_original_zero_result() {
        let outcome = EffectOutcome::aggregate_replacement_outcomes(
            EffectOutcome::count(0),
            [EffectOutcome::count(0).with_execution_fact(ExecutionFact::Accepted)],
        );
        assert_eq!(outcome.value, OutcomeValue::Count(0));
        assert!(outcome.execution_facts.contains(&ExecutionFact::Accepted));
        assert!(!EffectPredicate::Happened.evaluate_outcome(&outcome));
    }
    #[test]
    fn original_acceptance_survives_auxiliary_prevention() {
        let outcome = EffectOutcome::aggregate_replacement_outcomes(
            EffectOutcome::count(0).with_execution_fact(ExecutionFact::Accepted),
            [EffectOutcome::prevented()],
        );
        assert!(EffectPredicate::Happened.evaluate_outcome(&outcome));
    }
    #[test]
    fn owner_added_acceptance_and_failure_remain_authoritative_after_composition() {
        let outcome = EffectOutcome::aggregate_replacement_outcomes(
            EffectOutcome::count(0),
            [EffectOutcome::count(2)],
        )
        .with_execution_fact(ExecutionFact::Accepted);
        assert!(EffectPredicate::Happened.evaluate_outcome(&outcome));
        let failed = outcome.with_execution_fact(ExecutionFact::Impossible);
        assert!(!EffectPredicate::Happened.evaluate_outcome(&failed));
    }
}

#[cfg(test)]
mod retained_effect_model_tests {
    use super::*;

    #[test]
    fn retained_effect_model_survives_clone_without_changing_runtime_introspection() {
        let effect = Effect::gain_life(3);
        let before = format!("{effect:?}");
        let encoded = effect.with_serialized_model("canonical executable envelope");
        let cloned = encoded.clone();
        assert_eq!(
            encoded.serialized_model(),
            Some("canonical executable envelope")
        );
        assert_eq!(cloned.serialized_model(), encoded.serialized_model());
        assert_eq!(format!("{encoded:?}"), before);
        assert!(
            encoded
                .downcast_ref::<crate::effects::GainLifeEffect>()
                .is_some()
        );
        assert!(
            cloned
                .downcast_ref::<crate::effects::GainLifeEffect>()
                .is_some()
        );
    }

    #[test]
    fn retained_effect_model_cannot_describe_a_replaced_executor() {
        let original = Effect::gain_life(3).with_serialized_model("original gain-life model");
        let mut replaced = original.clone();
        replaced.0 = Effect::draw(1).0;
        assert_eq!(
            replaced.serialized_model(),
            None,
            "retaining metadata cannot authorize restoration of an unrelated executor"
        );
        assert_eq!(
            original.serialized_model(),
            Some("original gain-life model"),
            "replacing one clone cannot corrupt another"
        );
        assert_eq!(
            Effect::draw(1).serialized_model(),
            None,
            "an unencoded native callback is not an empty successful model"
        );
    }
}

impl ironsmith_core::library_movement::LibraryMovement for Effect {
    fn inspect_library_movement(
        &self,
        context: &mut ironsmith_core::library_movement::LibraryMovementContext,
    ) -> bool {
        use ironsmith_core::library_movement::payload_library_movement;
        use ironsmith_core::effect_capabilities::LibraryMovementPolicy;
        match self.0.library_movement_policy() {
            LibraryMovementPolicy::Leaf | LibraryMovementPolicy::Deferred => return false,
            LibraryMovementPolicy::Moves | LibraryMovementPolicy::Unknown => return true,
            LibraryMovementPolicy::Inspect => {}
        }
        if let Some(result) = self.0.inspect_library_movement_override(context) { return result; }
        if let Some(e) = self.downcast_ref::<crate::effects::ExileThenGrantPlayEffect>() {
            return context.selects_library(&e.target);
        }
        if let Some(e) = self.downcast_ref::<crate::effects::MayEffect>() {
            return context.inspect_branches([e.effects.as_slice(), &[]]);
        }
        if let Some(e) = self.downcast_ref::<crate::effects::UnlessPaysEffect>() {
            let mut payment = context.clone();
            if e.cost.inspect_library_movement(&mut payment) { return true; }
            let mut failure = context.clone();
            if failure.inspect_sequence(&e.effects) { return true; }
            context.merge_alternatives(&[payment, failure]);
            return false;
        }
        if let Some(e) = self.downcast_ref::<crate::effects::ForEachTaggedEffect>() {
            return context.inspect_iteration_origin(context.tag_library_origin(&e.tag), &e.effects);
        }
        if let Some(e) = self.downcast_ref::<crate::effects::ExchangeZonesEffect>() {
            return e.zone1 != e.zone2 && (e.zone1 == Zone::Library || e.zone2 == Zone::Library);
        }

        if let Some(moves) =
            payload_library_movement::<Effect, crate::costs::Cost, crate::continuous::Modification>(self.0.as_ref(), context)
        {
            return moves;
        }
        let mut found = false;
        self.0.visit_resolution_child_effects(&mut |child| found |= child.inspect_library_movement(context));
        found
    }
}
