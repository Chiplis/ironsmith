use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::events::EventKind;
use crate::game_state::GameState;
use crate::game_state::StackEntry;
use crate::ids::{ObjectId, PlayerId, StableId};
use crate::provenance::ProvNodeId;
use crate::triggers::{TriggerIdentity, TriggeredAbilityEntry};

mod zone_cycle;

const MAX_MANDATORY_ACTION_HISTORY: usize = 64;

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct EventOperands {
    player: Option<PlayerId>,
    controller: Option<PlayerId>,
    object: Option<crate::ids::ObjectId>,
    source: Option<crate::ids::ObjectId>,
    amount: Option<u32>,
    mana: Option<(Vec<crate::mana::ManaSymbol>, u64)>,
}

impl EventOperands {
    fn of(event: &crate::triggers::TriggerEvent) -> Self {
        use crate::events::{LifeGainEvent, LifeLossEvent, ManaAddedEvent};
        Self {
            player: event.player(),
            controller: event.controller(),
            object: event.object_id(),
            source: event.source_object(),
            amount: event.downcast::<LifeGainEvent>().map(|e| e.amount)
                .or_else(|| event.downcast::<LifeLossEvent>().map(|e| e.amount)),
            mana: event.downcast::<ManaAddedEvent>().map(|e| (e.mana.clone(), e.mana_multiplier)),
        }
    }
}

/// Structural identity for one automatically repeating rules procedure.
///
/// Provenance nodes and transient stack object IDs are deliberately excluded:
/// both change on every trip through a loop. The source's stable identity,
/// controller, procedure structure, triggering-event surface, and control
/// fingerprint are the rules-relevant identity of the action.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum MandatoryProcedureKind {
    Triggered {
        trigger: TriggerIdentity,
        event_kind: EventKind,
        event: EventOperands,
    },
    StackResolution {
        is_ability: bool,
        ability_index: Option<usize>,
        program: Option<Vec<u64>>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct MandatoryProcedureSignature {
    source: StableId,
    controller: PlayerId,
    kind: MandatoryProcedureKind,
    control_fingerprint: u64,
}

#[derive(Debug, Clone)]
pub(super) struct MandatoryProcedureObservation {
    signature: MandatoryProcedureSignature,
    blocks_mandatory_proof: bool,
    /// Player life totals when the procedure was observed (CR 104.3b
    /// progress check; not part of the structural identity).
    life_totals: Vec<i32>,
}

fn player_life_totals(game: &GameState) -> Vec<i32> {
    game.players.iter().map(|player| player.life).collect()
}

impl MandatoryProcedureObservation {
    #[cfg(test)]
    pub(super) fn from_stack_entry(game: &GameState, entry: &StackEntry) -> Option<Self> {
        Self::from_stack_entry_cached(game, entry, None)
    }

    pub(super) fn from_stack_entry_cached(
        game: &GameState,
        entry: &StackEntry,
        stack_cache: Option<&mut (u64, Vec<(ObjectId, Option<ObjectId>, ProvNodeId, PlayerId, usize, u64)>)>,
    ) -> Option<Self> {
        let source = entry
            .source_stable_id
            .or_else(|| game.object(entry.object_id).map(|object| object.stable_id))
            .or_else(|| {
                entry
                    .source_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.stable_id)
            })?;
        let kind = match (entry.trigger_identity, entry.triggering_event.as_ref()) {
            (Some(trigger), Some(event)) => MandatoryProcedureKind::Triggered {
                trigger,
                event_kind: event.kind(),
                event: EventOperands::of(event),
            },
            _ => MandatoryProcedureKind::StackResolution {
                is_ability: entry.is_ability,
                ability_index: entry.ability_index,
                program: entry.ability_effects.as_ref().map(|program| {
                    program.all_effects().into_iter().map(|effect| {
                        let mut state = DefaultHasher::new();
                        crate::trigger_identity::hash_effect(&mut state, effect);
                        state.finish()
                    }).collect()
                }),
            },
        };
        let blocks_mandatory_proof = entry.intervening_if.is_some()
            || !entry.target_assignments.is_empty()
            || entry
                .ability_effects
                .as_ref()
                .is_some_and(program_contains_control_branch);
        if blocks_mandatory_proof {
            return None;
        }
        let event_kind = entry.triggering_event.as_ref().map(|event| event.kind());
        Some(Self {
            signature: MandatoryProcedureSignature {
                source,
                controller: entry.controller,
                kind,
                control_fingerprint: source_control_fingerprint(
                    game,
                    source,
                    entry.source_snapshot.as_ref(),
                    event_kind,
                    stack_cache,
                ),
            },
            life_totals: player_life_totals(game),
            blocks_mandatory_proof,
        })
    }

    #[cfg(test)]
    pub(super) fn from_trigger_entry(game: &GameState, entry: &TriggeredAbilityEntry) -> Self {
        Self {
            signature: MandatoryProcedureSignature {
                source: entry.source_stable_id,
                controller: entry.controller,
                kind: MandatoryProcedureKind::Triggered {
                    trigger: entry.trigger_identity,
                    event_kind: entry.triggering_event.kind(),
                    event: EventOperands::of(&entry.triggering_event),
                },
                control_fingerprint: source_control_fingerprint(
                    game,
                    entry.source_stable_id,
                    entry.source_snapshot.as_ref(),
                    Some(entry.triggering_event.kind()),
                    None,
                ),
            },
            life_totals: player_life_totals(game),
            // CR 603.8 state conditions are checked when a trigger
            // is queued. They are not intervening conditions at resolution.
            blocks_mandatory_proof: (entry.ability.intervening_if.is_some()
                && entry.triggering_event.kind() != EventKind::StateTrigger)
                || !entry.ability.choices.is_empty()
                || program_contains_control_branch(&entry.ability.effects),
        }
    }

    pub(super) fn trigger_matches_signature(
        game: &GameState,
        entry: &TriggeredAbilityEntry,
        expected: &MandatoryProcedureSignature,
    ) -> bool {
        if entry.source_stable_id != expected.source
            || entry.controller != expected.controller
            || entry.ability.intervening_if.is_some()
            || !entry.ability.choices.is_empty()
            || program_contains_control_branch(&entry.ability.effects)
        {
            return false;
        }
        let kind = MandatoryProcedureKind::Triggered {
            trigger: entry.trigger_identity,
            event_kind: entry.triggering_event.kind(),
            event: EventOperands::of(&entry.triggering_event),
        };
        if kind != expected.kind {
            return false;
        }
        source_control_fingerprint(
            game,
            entry.source_stable_id,
            entry.source_snapshot.as_ref(),
            Some(entry.triggering_event.kind()),
            None,
        ) == expected.control_fingerprint
    }
}

fn program_contains_control_branch(program: &crate::resolution::ResolutionProgram) -> bool {
    program
        .all_effects()
        .into_iter()
        .any(effect_contains_control_branch)
}

// CR 732.6: "[A] unless [B]" is not a control branch for loop purposes. No
// player can be forced to perform [B]; if nobody does, the loop continues as
// though [A] were mandatory, and performing [B] changes the game state (the
// control fingerprint) so a paid branch never matches a repeated suffix.
fn effect_contains_control_branch(effect: &crate::effect::Effect) -> bool {
    if effect.downcast_ref::<crate::effects::MayEffect>().is_some()
        || effect
            .downcast_ref::<crate::effects::ChooseModeEffect>()
            .is_some()
        || effect
            .downcast_ref::<crate::effects::ConditionalEffect>()
            .is_some()
    {
        return true;
    }

    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        if !found && effect_contains_control_branch(child) {
            found = true;
        }
    });
    found
}

// Object handles are immutable snapshots. Mutation goes through Arc::make_mut,
// which dissociates cached Weak handles even when the game is the sole owner.
// Pointer identity is only a cache key; the resulting digest hashes every
// Object field and never contains an address or a process-local revision key.
thread_local! {
    static OBJECT_FINGERPRINTS: std::cell::RefCell<rustc_hash::FxHashMap<usize,
        (std::sync::Weak<crate::object::Object>, u64)>> = Default::default();
}

pub(crate) fn object_control_fingerprint(object: &std::sync::Arc<crate::object::Object>) -> u64 {
    let key = std::sync::Arc::as_ptr(object) as usize;
    if let Some(fingerprint) = OBJECT_FINGERPRINTS.with(|cache| {
        cache.borrow().get(&key).and_then(|(weak, fingerprint)| {
            weak.upgrade().filter(|live| std::sync::Arc::ptr_eq(live, object))
                .map(|_| *fingerprint)
        })
    }) { return fingerprint; }
    let mut hasher = DefaultHasher::new();
    crate::trigger_identity::hash_debug(&mut hasher, object.as_ref())
        .expect("hash-only formatting is infallible");
    let fingerprint = hasher.finish();
    OBJECT_FINGERPRINTS.with(|cache| {
        let mut cache = cache.borrow_mut();
        // This is a bounded disposable cache, never a search/legality limit.
        if cache.len() >= 8192 {
            cache.retain(|_, (object, _)| object.strong_count() != 0);
            if cache.len() >= 8192 { cache.clear(); }
        }
        cache.insert(key, (std::sync::Arc::downgrade(object), fingerprint));
    });
    fingerprint
}

// Hash a `StackEntry` by reference without cloning it or re-formatting its
// immutable `Arc`-backed event snapshots and payload.
fn hash_stack_entry(hasher: &mut DefaultHasher, entry: &StackEntry) {
    entry.object_id.hash(hasher);
    entry.ability_id.hash(hasher);
    crate::trigger_identity::hash_debug(hasher, &entry.ninjutsu_attack_target)
        .expect("hash-only formatting is infallible");
    entry.controller.hash(hasher);
    entry.provenance.hash(hasher);
    entry.targets.hash(hasher);
    crate::trigger_identity::hash_debug(hasher, &entry.target_assignments)
        .expect("hash-only formatting is infallible");
    crate::trigger_identity::hash_debug(hasher, &entry.target_distributions)
        .expect("hash-only formatting is infallible");
    crate::trigger_identity::hash_debug(hasher, &entry.iteration)
        .expect("hash-only formatting is infallible");
    entry.x_value.hash(hasher);
    entry.activation_cost_has_x.hash(hasher);
    entry.activation_cost_has_tap.hash(hasher);
    crate::trigger_identity::hash_debug(hasher, &entry.mana_spent_on_activation)
        .expect("hash-only formatting is infallible");
    crate::trigger_identity::hash_debug(hasher, &entry.activation_mana_budget)
        .expect("hash-only formatting is infallible");
    crate::trigger_identity::hash_debug(hasher, &entry.ability_effects)
        .expect("hash-only formatting is infallible");
    crate::trigger_identity::hash_debug(hasher, &entry.linked_exile_owner)
        .expect("hash-only formatting is infallible");
    crate::trigger_identity::hash_debug(hasher, &entry.source_number_owner)
        .expect("hash-only formatting is infallible");
    crate::trigger_identity::hash_debug(hasher, &entry.mana_usage_restrictions)
        .expect("hash-only formatting is infallible");
    entry.mana_source_chosen_creature_type.hash(hasher);
    entry.is_ability.hash(hasher);
    crate::trigger_identity::hash_debug(hasher, &entry.casting_method)
        .expect("hash-only formatting is infallible");
    crate::trigger_identity::hash_debug(hasher, &entry.optional_costs_paid)
        .expect("hash-only formatting is infallible");
    entry.defending_player.hash(hasher);
    crate::trigger_identity::hash_debug(hasher, &entry.defending_player_reference)
        .expect("hash-only formatting is infallible");
    entry.chosen_player.hash(hasher);
    entry.chapter_ability_source.hash(hasher);
    entry.battle_defeat_source.hash(hasher);
    entry.source_stable_id.hash(hasher);
    if let Some(snapshot) = &entry.source_snapshot {
        1u8.hash(hasher);
        snapshot.fingerprint().hash(hasher);
    } else {
        0u8.hash(hasher);
    }
    entry.source_name.hash(hasher);
    if let Some(event) = &entry.triggering_event {
        1u8.hash(hasher);
        event.hash_control_fields(hasher);
    } else {
        0u8.hash(hasher);
    }
    entry.event_value_amount.hash(hasher);
    entry.trigger_identity.hash(hasher);
    entry.ability_index.hash(hasher);
    crate::trigger_identity::hash_debug(hasher, &entry.activation_origin)
        .expect("hash-only formatting is infallible");
    crate::trigger_identity::hash_debug(hasher, &entry.activation_definition)
        .expect("hash-only formatting is infallible");
    crate::trigger_identity::hash_debug(hasher, &entry.intervening_if)
        .expect("hash-only formatting is infallible");
    entry.chosen_modes.hash(hasher);
    entry.spliced_cards.hash(hasher);
    crate::trigger_identity::hash_debug(hasher, &entry.keyword_payment_contributions)
        .expect("hash-only formatting is infallible");
    entry.crew_contributors.hash(hasher);
    entry.saddle_contributors.hash(hasher);
    if !entry.tagged_objects.is_empty() {
        let mut tags: Vec<_> = entry.tagged_objects.iter().collect();
        tags.sort_by_key(|(k, _)| k.as_str());
        for (k, v) in tags {
            k.hash(hasher);
            v.len().hash(hasher);
            for snapshot in v {
                snapshot.fingerprint().hash(hasher);
            }
        }
    }
    if !entry.effect_outcomes.is_empty() {
        let mut outcomes: Vec<_> = entry.effect_outcomes.iter().collect();
        outcomes.sort_by_key(|(k, _)| k.0);
        for (k, v) in outcomes {
            k.hash(hasher);
            crate::trigger_identity::hash_debug(hasher, v)
                .expect("hash-only formatting is infallible");
        }
    }
}

fn source_control_fingerprint(
    game: &GameState,
    source: StableId,
    fallback: Option<&crate::snapshot::ObjectSnapshot>,
    repeating_event: Option<EventKind>,
    stack_cache: Option<&mut (u64, Vec<(ObjectId, Option<ObjectId>, ProvNodeId, PlayerId, usize, u64)>)>,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    for player in &game.players {
        let mut player = player.clone();
        if matches!(
            repeating_event,
            Some(EventKind::LifeGain | EventKind::LifeLoss)
        ) {
            // The repeating life event may be unbounded without influencing
            // whether the same procedure remains mandatory. Preserve every
            // other player field so finite resource/control changes still
            // produce a different fingerprint.
            player.life = 0;
        }
        if matches!(repeating_event, Some(EventKind::ManaAdded)) {
            // A triggered mana procedure can add the same unit forever. The
            // growing pool is the repeated event's payload, not an exit from
            // the procedure; preserve all non-mana resources and object state.
            player.mana_pool = crate::player::ManaPool::default();
            player.restricted_mana.clear();
            player.mana_source_provenance.clear();
        }
        crate::trigger_identity::hash_debug(&mut hasher, &player)
            .expect("hash-only formatting is infallible");
    }
    game.turn.hash(&mut hasher);
    {
        let stack_len = game.stack.len().saturating_sub(1);
        match stack_cache {
            Some((cached_epoch, cached_entries)) => {
                let epoch = game.stack_edit_epoch();
                if *cached_epoch != epoch {
                    cached_entries.clear();
                    *cached_epoch = epoch;
                }
                if cached_entries.len() > stack_len {
                    cached_entries.truncate(stack_len);
                }
                for (i, entry) in game.stack.iter().take(stack_len).enumerate() {
                    let key = (
                        entry.object_id,
                        entry.ability_id,
                        entry.provenance,
                        entry.controller,
                        entry.targets.len(),
                    );
                    let entry_hash = if let Some(&(oid, aid, prov, ctrl, tlen, h)) =
                        cached_entries.get(i)
                        && (oid, aid, prov, ctrl, tlen) == key
                    {
                        #[cfg(feature = "paranoid-invariants")]
                        {
                            let mut check = DefaultHasher::default();
                            hash_stack_entry(&mut check, entry);
                            assert_eq!(h, check.finish(), "stale stack entry hash cache at index {i}");
                        }
                        h
                    } else {
                        let mut eh = DefaultHasher::default();
                        hash_stack_entry(&mut eh, entry);
                        let h = eh.finish();
                        if i < cached_entries.len() {
                            cached_entries[i] = (key.0, key.1, key.2, key.3, key.4, h);
                        } else {
                            debug_assert_eq!(i, cached_entries.len());
                            cached_entries.push((key.0, key.1, key.2, key.3, key.4, h));
                        }
                        h
                    };
                    entry_hash.hash(&mut hasher);
                }
            }
            None => {
                for entry in game.stack.iter().take(stack_len) {
                    let mut eh = DefaultHasher::default();
                    hash_stack_entry(&mut eh, entry);
                    eh.finish().hash(&mut hasher);
                }
            }
        }
    }
    for object_id in game.object_ids_in_deterministic_order() {
        if let Some(object) = game.shared_object(object_id) {
            object_control_fingerprint(object).hash(&mut hasher);
        }
    }
    if game.find_object_by_stable_id(source).is_none() {
        if let Some(snapshot) = fallback {
            crate::trigger_identity::hash_debug(&mut hasher, snapshot)
                .expect("hash-only formatting is infallible");
        } else {
            source.hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn action_involves_loop_object(
    game: &GameState,
    action: &crate::decision::LegalAction,
    loop_sources: &std::collections::HashSet<StableId>,
) -> bool {
    use crate::decision::LegalAction;
    let object = match action {
        LegalAction::PassPriority => return false,
        LegalAction::ActivateAbility { source, .. }
        | LegalAction::ActivateManaAbility { source, .. } => *source,
        LegalAction::CastSpell { spell_id, .. } => *spell_id,
        LegalAction::PlayLand { land_id } | LegalAction::PlayLandBackFace { land_id } => *land_id,
        LegalAction::TurnFaceUp { creature_id, .. } => *creature_id,
        _ => return false,
    };
    game.object(object)
        .is_some_and(|object| loop_sources.contains(&object.stable_id))
}

impl MandatoryProcedureSignature {
    #[cfg(test)]
    fn triggered(source: StableId, controller: PlayerId, trigger: TriggerIdentity) -> Self {
        Self {
            source,
            controller,
            kind: MandatoryProcedureKind::Triggered {
                trigger,
                event_kind: EventKind::LifeGain,
                event: EventOperands { player: Some(controller), amount: Some(1), ..Default::default() },
            },
            control_fingerprint: 0,
        }
    }
}

/// A historical priority window is immutable. Cloning a continuation
/// should never recursively clone all earlier worlds. GameState has
/// interior-mutable caches, so fork a private query only when a repeated
/// suffix actually needs this window (CR 732.5).
#[derive(Debug, Clone)]
struct HistoricalWindow(std::sync::Arc<std::sync::Mutex<GameState>>);

impl HistoricalWindow {
    fn capture(game: &GameState) -> Self {
        Self(std::sync::Arc::new(std::sync::Mutex::new(game.clone())))
    }

    fn offers_loop_action(
        &self,
        sources: &std::collections::HashSet<StableId>,
    ) -> Result<bool, super::GameLoopError> {
        let game = self.query();
        for player in game.priority_team_players() {
            if crate::decision::compute_legal_actions(&game, player)?
                .into_iter()
                .chain(crate::decision::compute_commander_actions(&game, player)?)
                .any(|action| action_involves_loop_object(&game, &action, sources))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn query(&self) -> GameState {
        self.0.lock().expect("historical priority window").clone()
    }
}

/// Tracks the mandatory rules-procedure sequence within one priority epoch.
///
/// Any player-visible alternative action invalidates the candidate sequence.
/// A draw is reported only after an action suffix has actually repeated and
/// the trigger queue contains the action that would begin the same suffix
/// again. This prevents a completed finite sequence from being mistaken for a
/// loop merely because its final two actions happened to share an identity.
#[derive(Debug, Clone, Default)]
pub(super) struct MandatoryLoopTracker {
    zone_cycle: zone_cycle::ZoneCycle,
    actions: Vec<MandatoryProcedureSignature>,
    life_history: Vec<Vec<i32>>,
    optional_action_seen: bool,
    pending_windows: Vec<HistoricalWindow>,
    history_windows: Vec<Vec<HistoricalWindow>>,
    stack_hash_cache: (u64, Vec<(ObjectId, Option<ObjectId>, ProvNodeId, PlayerId, usize, u64)>),
}

impl MandatoryLoopTracker {
    pub(super) fn observe_stack_entry(
        &mut self,
        game: &GameState,
        entry: &StackEntry,
    ) -> Option<MandatoryProcedureObservation> {
        MandatoryProcedureObservation::from_stack_entry_cached(
            game,
            entry,
            Some(&mut self.stack_hash_cache),
        )
    }

    pub(super) fn reset(&mut self) {
        self.zone_cycle = Default::default();
        self.reset_actions();
    }

    fn reset_actions(&mut self) {
        self.actions.clear();
        self.life_history.clear();
        self.pending_windows.clear();
        self.history_windows.clear();
        self.optional_action_seen = false;
    }

    /// False once a player has had a real choice: `observe_resolution` then
    /// resets without reading what it is given.
    pub(super) fn observes_resolutions(&self) -> bool {
        !self.optional_action_seen
    }

    pub(super) fn observe_priority_snapshot(&mut self, game: &GameState) {
        // Empty-stack passes cannot participate in a mandatory resolution loop.
        if !game.stack.is_empty() && !self.optional_action_seen {
            self.pending_windows.push(HistoricalWindow::capture(game));
        }
    }

    pub(super) fn observe_priority_window(&mut self, forced_pass: bool) {
        if !forced_pass {
            self.optional_action_seen = true;
        }
    }

    pub(super) fn observe_player_action(&mut self) {
        self.reset();
        self.optional_action_seen = true;
    }

    #[cfg(test)]
    pub(super) fn observe_resolution(
        &mut self,
        resolved: Option<MandatoryProcedureObservation>,
        queued: impl IntoIterator<Item = MandatoryProcedureObservation>,
    ) -> Result<Option<std::collections::HashSet<PlayerId>>, super::GameLoopError> {
        let queued: Vec<_> = queued.into_iter().collect();
        self.observe_resolution_matching(resolved, |expected| {
            queued.iter().any(|candidate| {
                !candidate.blocks_mandatory_proof && candidate.signature == *expected
            })
        })
    }

    pub(super) fn observe_resolution_for_triggers<'a>(
        &mut self,
        game: &GameState,
        resolved: Option<MandatoryProcedureObservation>,
        queued: impl IntoIterator<Item = &'a TriggeredAbilityEntry>,
    ) -> Result<Option<std::collections::HashSet<PlayerId>>, super::GameLoopError> {
        self.observe_resolution_matching(resolved, |expected| {
            queued.into_iter().any(|entry| {
                MandatoryProcedureObservation::trigger_matches_signature(game, entry, expected)
            })
        })
    }

    fn observe_resolution_matching(
        &mut self,
        resolved: Option<MandatoryProcedureObservation>,
        queued_matches: impl FnOnce(&MandatoryProcedureSignature) -> bool,
    ) -> Result<Option<std::collections::HashSet<PlayerId>>, super::GameLoopError> {
        let checkpoint = self.clone();
        let result = (|| {
        if self.optional_action_seen {
            self.reset();
            return Ok(None);
        }
        let Some(resolved) = resolved else {
            self.reset();
            return Ok(None);
        };
        if let Some(controllers) = self.zone_cycle.observe(&self.pending_windows)? {
            return Ok(Some(controllers));
        }
        if resolved.blocks_mandatory_proof {
            self.reset_actions();
            return Ok(None);
        }

        self.actions.push(resolved.signature);
        self.life_history.push(resolved.life_totals);
        self.history_windows
            .push(std::mem::take(&mut self.pending_windows));
        if self.actions.len() > MAX_MANDATORY_ACTION_HISTORY {
            let overflow = self.actions.len() - MAX_MANDATORY_ACTION_HISTORY;
            self.actions.drain(..overflow);
            self.life_history.drain(..overflow);
            self.history_windows.drain(..overflow);
        }

        let Some((next_expected, controllers)) = self.repeated_suffix_next_action() else {
            return Ok(None);
        };
        if !queued_matches(&next_expected) {
            return Ok(None);
        }
        // Resolve historical unknowns only when they could establish a draw.
        // Drop the prefix through the last optional window, exactly as eager
        // observe_priority_window would have reset it at that resolution.
        // CR 732.5: only actions called for by objects involved in the loop
        // make it optional; an unrelated available exit forces nothing.
        let loop_sources: std::collections::HashSet<StableId> =
            self.actions.iter().map(|signature| signature.source).collect();
        let mut last_optional = None;
        for (index, windows) in self.history_windows.iter().enumerate() {
            for window in windows {
                if window.offers_loop_action(&loop_sources)? {
                    last_optional = Some(index);
                    break;
                }
            }
        }
        if let Some(index) = last_optional {
            self.actions.drain(..=index);
            self.history_windows.drain(..=index);
            return Ok(self
                .repeated_suffix_next_action()
                .and_then(|(next, controllers)| (next == next_expected).then_some(controllers)));
        }
        Ok(Some(controllers))
            })();
        if result.is_err() { *self = checkpoint; }
        result
    }

    /// CR 104.3b / 732.4: a repeating chain that lowers a player's positive
    /// life total each cycle is finite (that player will lose), not a loop.
    fn cycle_makes_life_progress(&self, previous_start: usize, current_start: usize) -> bool {
        let (Some(previous), Some(current)) = (
            self.life_history.get(previous_start),
            self.life_history.get(current_start),
        ) else {
            return false;
        };
        previous
            .iter()
            .zip(current)
            .any(|(before, after)| after < before && *after > 0)
    }

    fn repeated_suffix_next_action(
        &self,
    ) -> Option<(
        MandatoryProcedureSignature,
        std::collections::HashSet<PlayerId>,
    )> {
        let len = self.actions.len();
        for cycle_len in 1..=len / 2 {
            let previous_start = len - cycle_len * 2;
            let current_start = len - cycle_len;
            if self.actions[previous_start..current_start] == self.actions[current_start..]
                && !self.cycle_makes_life_progress(previous_start, current_start)
            {
                let controllers = self.actions[current_start..]
                    .iter()
                    .map(|signature| signature.controller)
                    .collect();
                return self
                    .actions
                    .get(current_start)
                    .cloned()
                    .map(|next| (next, controllers));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_fingerprint_cache_tracks_mutation_branches_and_rollback() {
        let alice = PlayerId::from_index(0);
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let card = crate::card::CardBuilder::new(crate::ids::CardId::from_raw(991_001), "Control object")
            .card_types(vec![crate::types::CardType::Creature]).build();
        let id = game.create_object_from_card(&card, alice, crate::zone::Zone::Battlefield);
        let digest = |game: &GameState| {
            let object = game.shared_object(id).unwrap();
            let cached = object_control_fingerprint(object);
            let mut raw = DefaultHasher::new();
            crate::trigger_identity::hash_debug(&mut raw, object.as_ref()).unwrap();
            assert_eq!(cached, raw.finish());
            cached
        };
        let initial = digest(&game);
        let weak = std::sync::Arc::downgrade(game.shared_object(id).unwrap());
        game.object_mut(id).unwrap().initial_controller = PlayerId::from_index(1);
        assert!(weak.upgrade().is_none(), "cache must not retain or mask sole-owner mutation");
        assert_ne!(initial, digest(&game));
        let rollback = game.clone();
        let rollback_digest = digest(&rollback);
        let mut sibling = game.clone();
        game.object_mut(id).unwrap().initial_controller = alice;
        sibling.object_mut(id).unwrap().owner = PlayerId::from_index(1);
        assert_ne!(digest(&game), digest(&sibling));
        game = rollback;
        assert_eq!(rollback_digest, digest(&game));
        let weak = std::sync::Arc::downgrade(game.shared_object(id).unwrap());
        drop(game);
        assert!(weak.upgrade().is_none(), "disposable cache must not retain the game");
    }

    fn observation(source: u64, trigger: u64) -> MandatoryProcedureObservation {
        observation_for(source, 0, trigger)
    }

    fn observation_for(source: u64, controller: u8, trigger: u64) -> MandatoryProcedureObservation {
        MandatoryProcedureObservation {
            signature: MandatoryProcedureSignature::triggered(
                StableId::from(crate::ids::ObjectId::from_raw(source)),
                PlayerId::from_index(controller),
                TriggerIdentity(trigger),
            ),
            blocks_mandatory_proof: false,
            life_totals: Vec::new(),
        }
    }

    #[test]
    fn historical_window_shares_only_the_frozen_position() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.priority_player = Some(alice);
        let mut tracker = MandatoryLoopTracker::default();
        tracker.pending_windows.push(HistoricalWindow::capture(&game));
        let fork = tracker.clone();
        assert!(std::sync::Arc::ptr_eq(
            &tracker.pending_windows[0].0,
            &fork.pending_windows[0].0
        ));
        game.turn.priority_player = Some(bob);
        let mut query = fork.pending_windows[0].query();
        assert_eq!(query.turn.priority_player, Some(alice));
        query.turn.priority_player = None;
        assert_eq!(tracker.pending_windows[0].query().turn.priority_player, Some(alice));
        tracker.reset();
        assert_eq!(fork.pending_windows[0].query().turn.priority_player, Some(alice));
    }

    #[test]
    fn deferred_windows_preserve_optional_action_breaks_in_historical_state() {
        let alice = PlayerId::from_index(0);
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        game.turn.priority_player = Some(alice);
        game.turn.active_player = alice;
        game.turn.phase = crate::game_state::Phase::FirstMain;
        game.turn.step = None;
        let land =
            crate::card::CardBuilder::new(crate::ids::CardId::from_raw(990_000), "Analysis land")
                .card_types(vec![crate::types::CardType::Land])
                .build();
        let id = game.create_object_from_card(&land, alice, crate::zone::Zone::Hand);
        let action = observation(1, 11);
        let mut deferred = MandatoryLoopTracker::default();
        deferred.pending_windows.push(HistoricalWindow::capture(&game));
        assert!(
            deferred
                .observe_resolution(Some(action.clone()), [action.clone()]).expect("fixture has complete replacement state")
                .is_none()
        );
        // The option no longer exists now, but it did exist at the first pass.
        game.move_object(
            id,
            crate::zone::Zone::Graveyard,
            crate::events::cause::EventCause::effect(),
        );
        deferred.pending_windows.push(HistoricalWindow::capture(&game));
        assert!(
            deferred
                .observe_resolution(Some(action.clone()), [action.clone()]).expect("fixture has complete replacement state")
                .is_none()
        );
        deferred.pending_windows.push(HistoricalWindow::capture(&game));
        assert!(
            deferred
                .observe_resolution(Some(action.clone()), [action]).expect("fixture has complete replacement state")
                .is_some()
        );
    }

    #[test]
    fn repeated_forced_cycle_requires_the_next_action_to_be_queued() {
        let a = observation(1, 11);
        let b = observation(2, 22);
        let mut tracker = MandatoryLoopTracker::default();

        assert!(
            tracker
                .observe_resolution(Some(a.clone()), [b.clone()]).expect("fixture has complete replacement state")
                .is_none()
        );
        assert!(
            tracker
                .observe_resolution(Some(b.clone()), [a.clone()]).expect("fixture has complete replacement state")
                .is_none()
        );
        assert!(
            tracker
                .observe_resolution(Some(a.clone()), [b.clone()]).expect("fixture has complete replacement state")
                .is_none()
        );
        assert!(tracker.observe_resolution(Some(b), [a]).expect("fixture has complete replacement state").is_some());
    }

    #[test]
    fn optional_action_breaks_the_mandatory_cycle_candidate() {
        let action = observation(1, 11);
        let mut tracker = MandatoryLoopTracker::default();

        assert!(
            tracker
                .observe_resolution(Some(action.clone()), [action.clone()]).expect("fixture has complete replacement state")
                .is_none()
        );
        tracker.observe_priority_window(false);
        assert!(
            tracker
                .observe_resolution(Some(action.clone()), [action.clone()]).expect("fixture has complete replacement state")
                .is_none()
        );
        assert!(
            tracker
                .observe_resolution(Some(action.clone()), [action.clone()]).expect("fixture has complete replacement state")
                .is_none()
        );
        tracker.observe_priority_window(false);
        assert!(
            tracker
                .observe_resolution(Some(action.clone()), [action]).expect("fixture has complete replacement state")
                .is_none()
        );
    }

    #[test]
    fn repeated_cycle_reports_every_involved_object_controller() {
        let a = observation_for(1, 0, 11);
        let b = observation_for(2, 2, 22);
        let mut tracker = MandatoryLoopTracker::default();

        assert!(
            tracker
                .observe_resolution(Some(a.clone()), [b.clone()]).expect("fixture has complete replacement state")
                .is_none()
        );
        assert!(
            tracker
                .observe_resolution(Some(b.clone()), [a.clone()]).expect("fixture has complete replacement state")
                .is_none()
        );
        assert!(
            tracker
                .observe_resolution(Some(a.clone()), [b.clone()]).expect("fixture has complete replacement state")
                .is_none()
        );
        let controllers = tracker
            .observe_resolution(Some(b), [a])
            .expect("fixture has complete replacement state")
            .expect("the repeated mandatory suffix should be proved");
        assert_eq!(
            controllers,
            std::collections::HashSet::from([PlayerId::from_index(0), PlayerId::from_index(2),])
        );
    }
}
