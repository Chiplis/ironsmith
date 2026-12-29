use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::color::ColorSet;
use crate::effects::ExecutionError;
use crate::events::EnterBattlefieldEvent;
use crate::events::combat::{CreatureAttackedEvent, CreatureBlockedEvent};
use crate::events::other::CounterPlacedEvent;
use crate::events::other::{
    CardDiscardedEvent, CardsDrawnEvent, ControlChangedEvent, KeywordActionEvent,
    KeywordActionKind, SearchLibraryEvent,
};
use crate::events::permanents::SacrificeEvent;
use crate::events::spells::SpellCastEvent;
use crate::events::tokens::CreateTokensEvent;
use crate::events::zones::ZoneChangeEvent;
use crate::events::{DamageEvent, DamageTarget, EventKind, LifeGainEvent, LifeLossEvent};
use crate::filter::{ObjectFilterExt as _, PlayerFilterExt as _};
use crate::game_state::GameState;
use crate::game_state::TurnCounterTracker;
use crate::ids::{ObjectId, PlayerId, StableId};
use crate::provenance::{ProvNodeId, ProvenanceGraph};
use crate::snapshot::ObjectSnapshot;
use crate::static_abilities::StaticAbilityInstanceId;
use crate::triggers::TriggerEvent;
use crate::triggers::TriggerIdentity;
use crate::types::{CardType, Subtype};
use crate::zone::Zone;
use ironsmith_core::TurnHistoryCount;

/// Keep draw-history leaves wide until the numeric interpreter reaches its
/// scalar boundary. Empty retained history is a genuine zero; a total past the
/// wide range saturates like every other game quantity.
fn checked_draw_history_total(
    counts: impl IntoIterator<Item = usize>,
) -> Result<i64, ExecutionError> {
    Ok(counts.into_iter().fold(0i64, |total, count| {
        total.saturating_add(i64::try_from(count).unwrap_or(i64::MAX))
    }))
}

/// One ingested trigger/event observation for the current turn.
#[derive(Debug, Clone)]
pub struct TurnEventRecord {
    pub event: TriggerEvent,
    pub object_snapshot: Option<ObjectSnapshot>,
    pub source_snapshot: Option<ObjectSnapshot>,
}

impl TurnEventRecord {
    /// Whether this event record contains rules-relevant information about a
    /// player's action or its result.
    ///
    /// The event envelope identifies direct actors/affected players, while the
    /// captured object/source snapshots retain controller and owner identity
    /// after the object itself changes zones or leaves the game.
    pub fn involves_player(&self, player: PlayerId) -> bool {
        self.event.player() == Some(player)
            || self.event.controller() == Some(player)
            || self
                .object_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.controller == player || snapshot.owner == player)
            || self
                .source_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.controller == player || snapshot.owner == player)
    }
}

/// Ordered immutable observations shared by speculative game branches. An
/// append/retain/truncate changes only this collection; recorded snapshots are
/// never edited through the collection's API.
///
/// Records live in slots. Removing one leaves an empty slot, so no other
/// record's slot (and no occurrence index entry) moves; slots are compacted
/// only once empty ones outnumber records. Every public view (`len`, `iter`,
/// `last`, indexing, `truncate`) sees just the records, in record order.
/// Staging republishes events by removing an earlier record, and shifting
/// every later record for each removal made a busy turn quadratic.
#[derive(Clone, Default)]
pub struct TurnEventRecords {
    slots: im::Vector<Option<Arc<TurnEventRecord>>>,
    live: usize,
    spells: SpellCastIndex,
    occurrences: OccurrenceIndex,
    /// Record slots by event provenance (non-default only), for
    /// `remove_staged_event`, which otherwise scanned the turn per event.
    /// Only histories that remove by provenance need this index. Committed
    /// records normally append for a whole turn without using it once.
    provenances: Option<ProvenanceIndex>,
}

type ProvenanceIndex = SlotIndex<ProvNodeId>;
/// Staging one event and immediately publishing it should not allocate
/// two persistent hash tables. Short histories use a compact list of keys
/// before switching to the persistent map for long-lived journals.
#[derive(Clone, Default)]
enum SlotIndex<K: Clone + Eq + std::hash::Hash> {
    #[default]
    Empty,
    Single(K, RecordSlots),
    // Most keys have exactly one occurrence. Copy a flat list on a
    // speculative append until the first alias or a longer history.
    Short(Arc<Vec<(K, usize)>>),
    Table(crate::game_state::PersistentMap<K, RecordSlots>),
}

impl<K: Clone + Eq + std::hash::Hash> SlotIndex<K> {
    #[cfg(test)]
    fn is_empty(&self) -> bool {
        match self {
            Self::Empty => true,
            Self::Single(..) => false,
            Self::Short(entries) => entries.is_empty(),
            Self::Table(index) => index.is_empty(),
        }
    }

    fn get(&self, key: &K) -> Option<&[usize]> {
        match self {
            Self::Empty => None,
            Self::Single(held, slots) => (held == key).then_some(slots.as_slice()),
            Self::Short(entries) => entries.iter()
                .find_map(|(held, slot)| (held == key).then_some(std::slice::from_ref(slot))),
            Self::Table(index) => index.get(key).map(RecordSlots::as_slice),
        }
    }

    fn insert(&mut self, key: K, slots: RecordSlots) {
        match self {
            Self::Empty => *self = Self::Single(key, slots),
            Self::Single(held, existing) if *held == key => *existing = slots,
            Self::Single(held, existing) => {
                if let (RecordSlots::One(first), RecordSlots::One(second)) = (&*existing, &slots) {
                    *self = Self::Short(Arc::new(vec![(held.clone(), *first), (key, *second)]));
                } else {
                    let mut index = crate::game_state::PersistentMap::default();
                    index.insert(held.clone(), existing.clone());
                    index.insert(key, slots);
                    *self = Self::Table(index);
                }
            }
            Self::Short(entries) => {
                // Bound linear scans and checkpoint copies to 64 pairs
                // (1 KiB for the occurrence index on a 64-bit host).
                if let RecordSlots::One(slot) = &slots && entries.len() < 64 {
                    if let Some(at) = entries.iter().position(|(held, _)| held == &key) {
                        Arc::make_mut(entries)[at].1 = *slot;
                    } else if let Some(unique) = Arc::get_mut(entries) {
                        unique.push((key, *slot));
                    } else {
                        let mut next = Vec::with_capacity(entries.len() + 1);
                        next.extend_from_slice(entries);
                        next.push((key, *slot));
                        *entries = Arc::new(next);
                    }
                } else {
                    let mut index = crate::game_state::PersistentMap::default();
                    index.extend(entries.iter().map(|(k,slot)| (k.clone(), RecordSlots::One(*slot))));
                    index.insert(key, slots);
                    *self = Self::Table(index);
                }
            }
            Self::Table(index) => { index.insert(key, slots); }
        }
    }

    fn remove(&mut self, key: &K) {
        match self {
            Self::Single(held, _) if held == key => *self = Self::Empty,
            Self::Short(entries) => {
                if let Some(at) = entries.iter().position(|(held, _)| held == key) {
                    // Key order is private. Each key's slots stay sorted.
                    Arc::make_mut(entries).swap_remove(at);
                }
            }
            Self::Table(index) => { index.remove(key); }
            _ => {}
        }
    }
}

impl<K: Clone + Eq + std::hash::Hash> FromIterator<(K, RecordSlots)> for SlotIndex<K> {
    fn from_iter<I: IntoIterator<Item = (K, RecordSlots)>>(iter: I) -> Self {
        let mut index = Self::Empty;
        for (key, slots) in iter {
            index.insert(key, slots);
        }
        index
    }
}

/// An event usually has one record. Keep that slot inline, retaining
/// sorted occurrences for aliases and shared event provenance.
#[derive(Clone)]
enum RecordSlots {
    One(usize),
    Many(Arc<[usize]>),
}

impl RecordSlots {
    fn from_vec(slots: Vec<usize>) -> Self {
        match slots.as_slice() {
            [only] => Self::One(*only),
            _ => Self::Many(slots.into()),
        }
    }

    fn as_slice(&self) -> &[usize] {
        match self {
            Self::One(slot) => std::slice::from_ref(slot),
            Self::Many(slots) => slots,
        }
    }
}

fn index_slot<K: std::hash::Hash + Eq + Clone>(index: &mut SlotIndex<K>, key: K, slot: usize) {
    let Some(existing) = index.get(&key) else {
        index.insert(key, RecordSlots::One(slot));
        return;
    };
    let mut slots = existing.to_vec();
    let at = slots.partition_point(|&p| p < slot);
    slots.insert(at, slot);
    index.insert(key, RecordSlots::Many(slots.into()));
}

fn unindex_slot<K: std::hash::Hash + Eq + Clone>(index: &mut SlotIndex<K>, key: K, slot: usize) {
    let Some(existing) = index.get(&key) else { return };
    if let [held] = existing {
        if *held == slot {
            index.remove(&key);
        }
        return;
    }
    let mut slots = existing.to_vec();
    slots.retain(|&p| p != slot);
    if slots.is_empty() {
        index.remove(&key);
    } else {
        index.insert(key, RecordSlots::from_vec(slots));
    }
}

fn record_provenance(record: &TurnEventRecord) -> Option<ProvNodeId> {
    let provenance = record.event.provenance();
    (provenance != ProvNodeId::default()).then_some(provenance)
}

/// Record slots by event occurrence (`TriggerEvent::occurrence_key`, the
/// occurrence's allocation address, which stays unique while a record holds
/// it). Identity lookups used to scan the whole turn's records once per
/// event, making every event linear in the turn's length. Each mutator below
/// keeps this equal to a fresh scan.
type OccurrenceIndex = SlotIndex<usize>;

/// The spells of this collection's `SpellCastEvent` records, in record order.
/// Every object snapshot asks for a spell's cast order, and scanning the
/// whole turn's records for it made each snapshot linear in the turn's
/// length. Each mutator below keeps this equal to a fresh scan.
type SpellCastIndex = im::Vector<ObjectId>;

fn record_cast_spell(record: &TurnEventRecord) -> Option<ObjectId> {
    record.event.downcast::<SpellCastEvent>().map(|event| event.spell)
}

impl std::fmt::Debug for TurnEventRecords {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_list().entries(self.iter()).finish()
    }
}

/// The records of a `TurnEventRecords`, skipping empty slots.
pub struct TurnEventRecordsIter<'a> {
    slots: im::vector::Iter<'a, Option<Arc<TurnEventRecord>>>,
    remaining: usize,
}

impl<'a> Iterator for TurnEventRecordsIter<'a> {
    type Item = &'a TurnEventRecord;
    fn next(&mut self) -> Option<Self::Item> {
        for slot in self.slots.by_ref() {
            if let Some(record) = slot {
                self.remaining -= 1;
                return Some(record.as_ref());
            }
        }
        None
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl DoubleEndedIterator for TurnEventRecordsIter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        while let Some(slot) = self.slots.next_back() {
            if let Some(record) = slot {
                self.remaining -= 1;
                return Some(record.as_ref());
            }
        }
        None
    }
}

impl ExactSizeIterator for TurnEventRecordsIter<'_> {}

impl TurnEventRecords {
    pub fn len(&self) -> usize {
        self.live
    }
    pub fn is_empty(&self) -> bool {
        self.live == 0
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &TurnEventRecord> + ExactSizeIterator {
        TurnEventRecordsIter { slots: self.slots.iter(), remaining: self.live }
    }
    pub fn last(&self) -> Option<&TurnEventRecord> {
        self.iter().next_back()
    }
    pub(crate) fn last_shared(&self) -> Option<Arc<TurnEventRecord>> {
        self.slots.iter().rev().find_map(|slot| slot.clone())
    }
    fn slot(&self, slot: usize) -> &Arc<TurnEventRecord> {
        self.slots[slot].as_ref().expect("indexed slot holds a record")
    }
    /// The spells cast by this collection's records, in record order.
    pub(crate) fn cast_spells(&self) -> &im::Vector<ObjectId> {
        #[cfg(feature = "paranoid-invariants")]
        assert!(
            self.spells.iter().copied().eq(self.iter().filter_map(record_cast_spell)),
            "spell-cast index diverged from the turn's records"
        );
        &self.spells
    }
    fn reindex_cast_spells(&mut self) {
        self.spells = self.iter().filter_map(record_cast_spell).collect();
    }
    fn reindex_occurrences(&mut self) {
        let mut index: std::collections::HashMap<usize, Vec<usize>> = Default::default();
        for (slot, record) in self.slots.iter().enumerate() {
            if let Some(record) = record {
                index.entry(record.event.occurrence_key()).or_default().push(slot);
            }
        }
        self.occurrences =
            index.into_iter().map(|(key, slots)| (key, RecordSlots::from_vec(slots))).collect();
        if self.provenances.is_some() {
            self.reindex_provenances();
        }
    }

    fn reindex_provenances(&mut self) {
        let mut index: std::collections::HashMap<ProvNodeId, Vec<usize>> = Default::default();
        for (slot, record) in self.slots.iter().enumerate() {
            if let Some(provenance) = record.as_deref().and_then(record_provenance) {
                index.entry(provenance).or_default().push(slot);
            }
        }
        self.provenances = Some(index.into_iter()
            .map(|(key, slots)| (key, RecordSlots::from_vec(slots))).collect());
    }

    /// Drop empty slots once they outnumber records (amortized constant per
    /// removal); every slot index changes, so the occurrence index is rebuilt.
    fn compact_if_sparse(&mut self) {
        let empty = self.slots.len() - self.live;
        if empty <= 32 || empty <= self.live {
            return;
        }
        self.slots = self.slots.iter().filter(|slot| slot.is_some()).cloned().collect();
        self.reindex_occurrences();
    }
    /// Index `record`, now in `slot`, by occurrence and provenance.
    fn index_record(&mut self, record: &TurnEventRecord, slot: usize) {
        index_slot(&mut self.occurrences, record.event.occurrence_key(), slot);
        if let Some(index) = &mut self.provenances
            && let Some(provenance) = record_provenance(record)
        {
            index_slot(index, provenance, slot);
        }
    }
    fn unindex_record(&mut self, record: &TurnEventRecord, slot: usize) {
        unindex_slot(&mut self.occurrences, record.event.occurrence_key(), slot);
        if let Some(index) = &mut self.provenances
            && let Some(provenance) = record_provenance(record)
        {
            unindex_slot(index, provenance, slot);
        }
    }
    /// Slots of the records with one (non-default) provenance, in record order.
    fn provenance_slots(&mut self, provenance: ProvNodeId) -> &[usize] {
        if self.provenances.is_none() {
            self.reindex_provenances();
        }
        let index = self.provenances.as_ref().expect("initialized above");
        #[cfg(feature = "paranoid-invariants")]
        {
            let scanned: Vec<usize> = self
                .slots
                .iter()
                .enumerate()
                .filter(|(_, record)| {
                    record.as_deref().and_then(record_provenance) == Some(provenance)
                })
                .map(|(slot, _)| slot)
                .collect();
            assert_eq!(
                scanned.as_slice(),
                index.get(&provenance).unwrap_or(&[]),
                "provenance index diverged from the turn's records"
            );
        }
        index.get(&provenance).unwrap_or(&[])
    }
    /// Slots of the records of one occurrence, in record order.
    fn occurrence_slots(&self, key: usize) -> &[usize] {
        #[cfg(feature = "paranoid-invariants")]
        {
            let scanned: Vec<usize> = self
                .slots
                .iter()
                .enumerate()
                .filter(|(_, record)| {
                    record.as_ref().is_some_and(|record| record.event.occurrence_key() == key)
                })
                .map(|(slot, _)| slot)
                .collect();
            assert_eq!(
                scanned.as_slice(),
                self.occurrences.get(&key).unwrap_or(&[]),
                "occurrence index diverged from the turn's records"
            );
        }
        self.occurrences.get(&key).unwrap_or(&[])
    }
    pub(crate) fn contains_occurrence(&self, key: usize) -> bool {
        !self.occurrence_slots(key).is_empty()
    }
    fn first_occurrence(&self, event: &TriggerEvent) -> Option<usize> {
        self.occurrence_slots(event.occurrence_key()).first().copied()
    }
    /// Rebuild the spell index only when this slot's contribution changes.
    fn set_record(&mut self, slot: usize, record: Arc<TurnEventRecord>) {
        let previous = self.slot(slot).clone();
        if Arc::ptr_eq(&previous, &record) {
            return;
        }
        let touches_cast = record_cast_spell(&previous) != record_cast_spell(&record);
        let reindex = previous.event.occurrence_key() != record.event.occurrence_key()
            || record_provenance(&previous) != record_provenance(&record);
        if reindex {
            self.unindex_record(&previous, slot);
            self.index_record(&record, slot);
        }
        self.slots.set(slot, Some(record));
        if touches_cast {
            self.reindex_cast_spells();
        }
    }
    pub(crate) fn push_shared(&mut self, record: Arc<TurnEventRecord>) {
        if let Some(spell) = record_cast_spell(&record) {
            self.spells.push_back(spell);
        }
        self.index_record(&record, self.slots.len());
        self.slots.push_back(Some(record));
        self.live += 1;
    }
    /// Preserve the original position while replacing an immutable receipt.
    pub(crate) fn replace_shared(&mut self, record: Arc<TurnEventRecord>) -> bool {
        let Some(slot) = self.first_occurrence(&record.event) else {
            return false;
        };
        self.set_record(slot, record);
        true
    }
    /// Capture only changes proof bits. The occurrence, spell and provenance
    /// indexes are unchanged, including for duplicate spell observations.
    fn capture_at(&mut self, slot: usize, event: &TriggerEvent) -> Arc<TurnEventRecord> {
        let previous = self.slot(slot);
        if (!event.ordinary_triggers_captured() || previous.event.ordinary_triggers_captured())
            && (!event.delayed_triggers_captured() || previous.event.delayed_triggers_captured())
        {
            return previous.clone();
        }
        let mut observation = previous.event.clone();
        observation.inherit_trigger_capture(event);
        let record = Arc::new(TurnEventRecord {
            event: observation,
            object_snapshot: previous.object_snapshot.clone(),
            source_snapshot: previous.source_snapshot.clone(),
        });
        self.slots.set(slot, Some(record.clone()));
        record
    }

    /// Enrich an already ingested occurrence without incrementing its counters
    /// or appending another observation. Collection replacement is branch-local.
    pub(crate) fn refresh_completed_action_record(
        &mut self,
        event: &TriggerEvent,
        object_snapshot: Option<ObjectSnapshot>,
        source_snapshot: Option<ObjectSnapshot>,
    ) -> Option<Arc<TurnEventRecord>> {
        if event.completed_action_provenance().is_none() {
            return None;
        }
        let Some(slot) = self.first_occurrence(event) else {
            return None;
        };
        let previous = self.slot(slot);
        let record = if previous.event.completed_action_provenance().is_some() {
            // A later wrapper may add trigger proof and contextual bindings,
            // but cannot recapture the completed action's characteristics.
            Arc::new(TurnEventRecord {
                event: event.with_completed_action_receipt(&previous.event),
                object_snapshot: previous.object_snapshot.clone(),
                source_snapshot: previous.source_snapshot.clone(),
            })
        } else {
            Arc::new(TurnEventRecord {
                event: event.clone(),
                object_snapshot: event
                    .snapshot()
                    .cloned()
                    .or_else(|| previous.object_snapshot.clone())
                    .or(object_snapshot),
                source_snapshot: event
                    .source_snapshot()
                    .cloned()
                    .or_else(|| previous.source_snapshot.clone())
                    .or(source_snapshot),
            })
        };
        self.set_record(slot, record.clone());
        Some(record)
    }

    pub fn push(&mut self, record: TurnEventRecord) {
        self.push_shared(Arc::new(record));
    }
    pub fn clear(&mut self) {
        self.slots.clear();
        self.live = 0;
        self.spells.clear();
        self.occurrences = SlotIndex::Empty;
        self.provenances = None;
    }
    /// Keep the first `len` records.
    pub fn truncate(&mut self, len: usize) {
        if len >= self.live {
            return;
        }
        let mut seen = 0;
        let cut = self
            .slots
            .iter()
            .position(|slot| {
                if slot.is_some() {
                    if seen == len {
                        return true;
                    }
                    seen += 1;
                }
                false
            })
            .unwrap_or(self.slots.len());
        self.slots.truncate(cut);
        self.live = len;
        if !self.spells.is_empty() {
            self.reindex_cast_spells();
        }
        self.reindex_occurrences();
    }
    /// Remove the records `keep` rejects. `keep` sees each record once, in
    /// record order. Removed records leave empty slots (see the type docs).
    pub fn retain(&mut self, mut keep: impl FnMut(&TurnEventRecord) -> bool) {
        let removed: Vec<usize> = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(slot, record)| {
                record.as_ref().filter(|record| !keep(record)).map(|_| slot)
            })
            .collect();
        if removed.is_empty() {
            return;
        }
        let mut spells_changed = false;
        for &slot in &removed {
            let record = self.slot(slot).clone();
            spells_changed |= record_cast_spell(&record).is_some();
            self.unindex_record(&record, slot);
            self.slots.set(slot, None);
            self.live -= 1;
        }
        if spells_changed {
            self.reindex_cast_spells();
        }
        self.compact_if_sparse();
    }
    /// `retain(|record| record.event.occurrence_key() != key)`, visiting only
    /// that occurrence's slots through the index.
    pub(crate) fn remove_occurrence(&mut self, key: usize) {
        let slots = self.occurrence_slots(key);
        if !slots.is_empty() && slots.len() == self.live {
            self.clear();
        } else if !slots.is_empty() {
            self.remove_slots(slots.to_vec());
        }
    }
    /// `retain(|record| record.event.provenance() != provenance)` for a
    /// non-default provenance, visiting only its slots through the index.
    pub(crate) fn remove_provenance(&mut self, provenance: ProvNodeId) {
        let live = self.live;
        let slots = self.provenance_slots(provenance);
        if !slots.is_empty() && slots.len() == live {
            self.clear();
        } else if !slots.is_empty() {
            let removed = slots.to_vec();
            self.remove_slots(removed);
        }
    }
    fn remove_slots(&mut self, removed: Vec<usize>) {
        if removed.is_empty() {
            return;
        }
        let mut spells_changed = false;
        for slot in removed {
            let record = self.slot(slot).clone();
            spells_changed |= record_cast_spell(&record).is_some();
            self.unindex_record(&record, slot);
            self.slots.set(slot, None);
            self.live -= 1;
        }
        if spells_changed {
            self.reindex_cast_spells();
        }
        self.compact_if_sparse();
    }
    /// Records of one occurrence, in record order.
    pub(crate) fn occurrence_records(&self, key: usize) -> impl Iterator<Item = &TurnEventRecord> {
        self.occurrence_slots(key).iter().map(|&slot| self.slot(slot).as_ref())
    }
}

impl std::ops::Index<usize> for TurnEventRecords {
    type Output = TurnEventRecord;
    /// The `index`th record.
    fn index(&self, index: usize) -> &Self::Output {
        self.iter().nth(index).expect("record index out of bounds")
    }
}

/// Identity of one resolving spell or ability for per-turn "spell or ability
/// that caused ..." counts: its source, its resolution's object-id floor, and
/// which triggered or activated ability of that source it is.
pub type PileOrGuessInstructionKey =
    (ObjectId, Option<ObjectId>, Option<TriggerIdentity>, Option<usize>);

/// Unified owner for turn-scoped bookkeeping and history.
#[derive(Debug, Clone, Default)]
pub struct TurnHistory {
    pub event_records: TurnEventRecords,
    pub staged_event_records: TurnEventRecords,
    /// Native first-observation order for physical draws. Publication can
    /// promote a later staged receipt before an earlier one, so concatenating
    /// the two journals cannot establish draw ordinals. None is unknown history;
    /// only a fresh game or a new turn establishes a complete empty ledger.
    /// This is retained runtime evidence, never a serialized/public carrier.
    pub(crate) draw_occurrences: Option<TurnEventRecords>,
    /// Index into `event_records` where the simultaneous action whose events
    /// are being matched began (CR 603.2c: e.g. all combat damage of one
    /// step, CR 510.2). Records from that index on are the same event, not
    /// earlier ones, for "for the first time each turn". Transient: set and
    /// restored around one batch's trigger matching.
    pub simultaneous_batch_start: Option<usize>,
    pub turn_counters: TurnCounterTracker,
    actions: crate::cow::CowArc<TurnActions>,
}

impl std::ops::Deref for TurnHistory {
    type Target = TurnActions;

    fn deref(&self) -> &Self::Target {
        &self.actions
    }
}

impl std::ops::DerefMut for TurnHistory {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.actions
    }
}

/// Event publication updates the logs and event counts independently
/// of ability uses, combat totals and turn-start snapshots.
#[derive(Debug, Clone, Default)]
pub struct TurnActions {
    /// Completed operations by player; copied with the ordinary last-own-turn ledger.
    pub player_named_actions: im::HashMap<(PlayerId, String), u32>,
    pub player_named_actions_by_combat: im::HashMap<(u32, PlayerId, String), u32>,
    /// Exact public holder when this turn began. Fresh games have no monarch;
    /// authoritative restore requires a presence-bearing carrier for this fact.
    pub monarch_at_turn_start: Option<PlayerId>,
    /// Per-player snapshot taken before the untap step begins.
    pub untapped_lands_at_turn_start: im::HashMap<PlayerId, u32>,
    pub activated_abilities_this_turn: im::HashSet<(ObjectId, usize)>,
    /// Actual activations, keyed by acquisition instead of a mutable display slot.
    /// None is unretained history, never a completed zero. Fresh games and
    /// new turns explicitly establish a complete empty ledger.
    pub ability_activation_counts: Option<
        im::HashMap<
            (
                ObjectId,
                crate::continuous::AbilityOrigin,
                Option<ironsmith_core::LinkedExileDefinition>,
            ),
            u32,
        >,
    >,
    pub loyalty_abilities_activated_this_turn: im::HashSet<ObjectId>,
    pub activated_abilities_resolved_this_turn: im::HashMap<(ObjectId, usize), u32>,
    pub chosen_modes_by_ability_this_turn: HashMap<(ObjectId, usize), HashSet<usize>>,
    pub triggers_fired_this_turn: im::HashMap<(ObjectId, TriggerIdentity), u32>,
    pub triggered_abilities_resolved_this_turn: im::HashMap<(ObjectId, TriggerIdentity), u32>,
    /// Times each triggered ability's "Do this only once each turn" optional
    /// instruction was actually performed this turn.
    pub do_this_actions_this_turn: im::HashMap<(ObjectId, TriggerIdentity), u32>,
    pub foretell_actions_this_turn: im::HashSet<PlayerId>,
    pub mana_spent_to_cast_spells_this_turn: im::HashMap<PlayerId, u32>,
    pub players_attacked_this_turn: im::HashSet<PlayerId>,
    pub players_tapped_land_for_mana_this_turn: im::HashSet<PlayerId>,
    /// Player/counter pairs locked by a replacement effect for the rest of
    /// this turn (for example, "you can't get additional poison counters this
    /// turn"). The lock is established when that replacement applies, rather
    /// than retroactively counting counters received earlier in the turn.
    pub player_counter_locks_this_turn: im::HashSet<(PlayerId, crate::object::CounterType)>,
    pub die_rolls_this_turn: im::HashMap<PlayerId, Vec<u32>>,
    /// Completed physical rolls, including nonnumeric planar rolls. Ignored
    /// and superseded rerolls never enter this ordinal history.
    pub completed_die_rolls_this_turn: im::HashMap<PlayerId, u32>,
    /// Retained coin flips only; ignored replacement coins never count.
    pub completed_coin_flips_this_turn: im::HashMap<PlayerId, u32>,
    pub die_roll_result_adjustments_this_turn: im::HashSet<(ObjectId, StaticAbilityInstanceId)>,
    /// Source/player pairs for attached-object rule restrictions that player
    /// has paid to ignore until the turn ends.
    pub players_ignoring_attached_static_restrictions_this_turn: im::HashSet<(ObjectId, PlayerId)>,
    /// Source/player pairs for source-wide rule restrictions that the player
    /// has paid to ignore until the turn ends.
    pub players_ignoring_source_static_effects_this_turn: im::HashSet<(ObjectId, PlayerId)>,
    pub creatures_attacked_this_turn: im::HashSet<ObjectId>,
    /// Creatures each player declared as attackers this turn, keyed by the
    /// attacking player at declaration. "Attacked with" is a turn-history fact
    /// that survives the creature leaving the battlefield or changing control.
    pub creatures_attacked_by_player_this_turn: im::HashMap<PlayerId, im::HashSet<ObjectId>>,
    /// Players each player attacked with a declared attacker, keyed by
    /// (combat phase number this turn, attacking player). Creatures put onto
    /// the battlefield attacking never "attacked" (CR 508.4), and removal from
    /// combat doesn't undo the attack (CR 702.121a melee counts these).
    pub players_attacked_in_combat: im::HashMap<(u32, PlayerId), im::HashSet<PlayerId>>,
    /// The players each creature attacked during each active player's most
    /// recent combat, keyed by that active player and stamped with the
    /// (turn number, combat phase) the declaration belongs to. Survives turn
    /// changes: "an opponent ... that this creature didn't attack during your
    /// last combat" (Territorial Hellkite) reads an earlier turn's combat.
    pub last_combat_attacked_players:
        im::HashMap<PlayerId, ((u32, u32), HashMap<ObjectId, Vec<PlayerId>>)>,
    pub creatures_attacked_battles_this_turn: im::HashSet<ObjectId>,
    pub creature_attack_counts_this_turn: im::HashMap<ObjectId, u32>,
    pub crewed_this_turn: im::HashMap<ObjectId, Vec<ObjectId>>,
    /// Vehicles a crew ability of which resolved this turn (CR 702.122d:
    /// that is what "becomes crewed" means, so "for the first time each
    /// turn" is decided here, not when a crew cost is paid).
    pub crew_abilities_resolved_this_turn: im::HashSet<ObjectId>,
    pub saddled_this_turn: im::HashMap<ObjectId, Vec<ObjectId>>,
    /// Spells and abilities that made one or more players guess or group
    /// cards or permanents into piles this turn (CR 700.3), one entry per
    /// resolution: (source, first object id allocated after the resolution
    /// began, triggered-ability identity, activated-ability index).
    pub pile_or_guess_instructions_this_turn: im::HashSet<PileOrGuessInstructionKey>,
    pub spell_warped_this_turn: bool,
    /// Spells each player has cast this game (never cleared between turns).
    pub spells_cast_this_game: im::HashMap<PlayerId, u32>,
    /// Completed unqualified target history restored without fabricating old
    /// event records. Exact incarnations remain distinct after a zone change.
    checkpoint_targeted_objects: im::HashSet<ObjectId>,
}

impl TurnHistory {
    pub fn clear_for_new_turn(&mut self) -> u32 {
        let spells_cast_last_turn_total = self.total_spells_cast_this_turn();

        self.player_named_actions.clear();
        self.player_named_actions_by_combat.clear();
        self.monarch_at_turn_start = None;
        self.activated_abilities_this_turn.clear();
        self.ability_activation_counts = Some(Default::default());
        self.loyalty_abilities_activated_this_turn.clear();
        self.activated_abilities_resolved_this_turn.clear();
        self.chosen_modes_by_ability_this_turn.clear();
        self.triggers_fired_this_turn.clear();
        self.triggered_abilities_resolved_this_turn.clear();
        self.do_this_actions_this_turn.clear();
        self.turn_counters.clear();
        self.foretell_actions_this_turn.clear();
        self.mana_spent_to_cast_spells_this_turn.clear();
        self.players_attacked_this_turn.clear();
        self.players_tapped_land_for_mana_this_turn.clear();
        self.untapped_lands_at_turn_start.clear();
        self.player_counter_locks_this_turn.clear();
        self.die_rolls_this_turn.clear();
        self.completed_die_rolls_this_turn.clear();
        self.completed_coin_flips_this_turn.clear();
        self.die_roll_result_adjustments_this_turn.clear();
        self.players_ignoring_attached_static_restrictions_this_turn
            .clear();
        self.players_ignoring_source_static_effects_this_turn
            .clear();
        self.creatures_attacked_this_turn.clear();
        self.creatures_attacked_by_player_this_turn.clear();
        self.players_attacked_in_combat.clear();
        self.creatures_attacked_battles_this_turn.clear();
        self.creature_attack_counts_this_turn.clear();
        self.crewed_this_turn.clear();
        self.crew_abilities_resolved_this_turn.clear();
        self.saddled_this_turn.clear();
        self.pile_or_guess_instructions_this_turn.clear();
        self.spell_warped_this_turn = false;
        self.checkpoint_targeted_objects.clear();
        self.event_records.clear();
        self.staged_event_records.clear();
        self.draw_occurrences = Some(TurnEventRecords::default());
        self.simultaneous_batch_start = None;

        spells_cast_last_turn_total
    }

    /// Mark the start of one simultaneous action's events; returns the
    /// previous mark for [`Self::end_simultaneous_batch`].
    pub(crate) fn begin_simultaneous_batch(&mut self) -> Option<usize> {
        self.simultaneous_batch_start
            .replace(self.event_records.len())
    }

    pub(crate) fn end_simultaneous_batch(&mut self, previous: Option<usize>) {
        self.simultaneous_batch_start = previous;
    }

    /// Plain completed first-target facts. Provisional copy targets are not
    /// included: publication must finish before a continuation-free checkpoint.
    pub fn targeted_object_history_for_checkpoint(&self) -> Vec<ObjectId> {
        let mut ids = self.checkpoint_targeted_objects.clone();
        ids.extend(self.event_records.iter().filter_map(|record| {
            record
                .event
                .downcast::<crate::events::BecomesTargetedEvent>()
                .and_then(|targeted| targeted.target_object())
        }));
        let mut ids: Vec<_> = ids.into_iter().collect();
        ids.sort();
        ids
    }

    pub fn restore_targeted_object_history(&mut self, ids: Vec<ObjectId>) -> Result<(), String> {
        let unique: im::HashSet<_> = ids.iter().copied().collect();
        if unique.len() != ids.len() {
            return Err("duplicate exact object in completed target history".into());
        }
        self.checkpoint_targeted_objects = unique;
        Ok(())
    }

    pub(crate) fn object_was_targeted_before_checkpoint(&self, id: ObjectId) -> bool {
        self.checkpoint_targeted_objects.contains(&id)
    }

    /// `projected_records` restricted to one occurrence, in the same order.
    pub(crate) fn projected_occurrence_records(
        &self,
        key: usize,
    ) -> impl Iterator<Item = &TurnEventRecord> {
        self.event_records
            .occurrence_records(key)
            .chain(self.staged_event_records.occurrence_records(key))
    }

    pub(crate) fn projected_records(&self) -> impl DoubleEndedIterator<Item = &TurnEventRecord> {
        self.event_records
            .iter()
            .chain(self.staged_event_records.iter())
    }

    pub(crate) fn retain_trigger_capture_receipt(
        &mut self,
        event: &TriggerEvent,
        archive: &mut TurnEventRecords,
    ) -> bool {
        let committed = self.event_records.first_occurrence(event);
        let archived = archive.first_occurrence(event);
        // Only identical immutable records may share the enriched receipt.
        // Aliases of an occurrence can carry different snapshots or bindings.
        let shared = committed.zip(archived).is_some_and(|(current, past)| {
            Arc::ptr_eq(self.event_records.slot(current), archive.slot(past))
        });
        let record = committed.map(|slot| self.event_records.capture_at(slot, event));
        if let Some(slot) = archived {
            if shared {
                let updated = record.as_ref().expect("shared committed receipt");
                if !Arc::ptr_eq(archive.slot(slot), updated) {
                    archive.slots.set(slot, Some(updated.clone()));
                }
            } else {
                archive.capture_at(slot, event);
            }
        }
        let staged = self.staged_event_records.first_occurrence(event)
            .map(|slot| self.staged_event_records.capture_at(slot, event));
        if let Some(record) = record.or(staged) {
            self.retain_draw_occurrence(record, false);
            true
        } else {
            archived.is_some()
        }
    }

    /// Compose the immutable collection's receipt enrichment without recounting.
    pub(crate) fn refresh_completed_action_record(
        &mut self,
        event: &TriggerEvent,
        object_snapshot: Option<ObjectSnapshot>,
        source_snapshot: Option<ObjectSnapshot>,
    ) -> Option<Arc<TurnEventRecord>> {
        let record = self.event_records.refresh_completed_action_record(
            event,
            object_snapshot,
            source_snapshot,
        )?;
        self.retain_draw_occurrence(record.clone(), false);
        Some(record)
    }

    /// Keep the first physical observation's position through staging,
    /// promotion, receipt enrichment, and aliases from enclosing aggregates.
    /// An alias cannot change its drawing player or actual drawn cards.
    fn retain_draw_occurrence(&mut self, record: Arc<TurnEventRecord>, allow_new: bool) {
        let Some(draw) = record.event.downcast::<CardsDrawnEvent>() else {
            return;
        };
        let Some(records) = self.draw_occurrences.as_mut() else {
            return;
        };
        let previous = records
            .iter()
            .find(|previous| previous.event.ptr_eq(&record.event))
            .cloned();
        if let Some(previous) = previous {
            if !previous
                .event
                .downcast::<CardsDrawnEvent>()
                .is_some_and(|old| old.player == draw.player && old.cards == draw.cards)
            {
                // Do not rebuild uncertain chronology from publication order.
                self.draw_occurrences = None;
                return;
            }
            let record = if previous.event.completed_action_provenance().is_some() {
                Arc::new(TurnEventRecord {
                    event: record.event.with_completed_action_receipt(&previous.event),
                    object_snapshot: previous.object_snapshot,
                    source_snapshot: previous.source_snapshot,
                })
            } else {
                record
            };
            records.replace_shared(record);
        } else if allow_new {
            records.push_shared(record);
        } else {
            self.draw_occurrences = None;
        }
    }

    /// Require the native observation owner; public or manually reconstructed
    /// aggregate journals cannot silently supply an empty ordinal history.
    pub(crate) fn ordered_draw_occurrences(&self) -> Result<&TurnEventRecords, ExecutionError> {
        let incomplete = || {
            ExecutionError::IncompleteEvidence(
            "numbered draw trigger lacks complete native draw chronology; native recovery or replay required".into(),
        )
        };
        let records = self.draw_occurrences.as_ref().ok_or_else(incomplete)?;
        let retained: HashMap<_, _> = records
            .iter()
            .map(|record| (record.event.occurrence_key(), &record.event))
            .collect();
        for record in self.projected_records() {
            let Some(draw) = record.event.downcast::<CardsDrawnEvent>() else {
                continue;
            };
            if !retained
                .get(&record.event.occurrence_key())
                .and_then(|event| event.downcast::<CardsDrawnEvent>())
                .is_some_and(|old| old.player == draw.player && old.cards == draw.cards)
            {
                return Err(incomplete());
            }
        }
        Ok(records)
    }

    /// First/nonfirst needs occurrence evidence, not a narrowed numeric sum.
    /// Only the native owner can prove that an empty current history is empty.
    pub(crate) fn has_drawn_cards_this_turn(
        &self,
        player: PlayerId,
    ) -> Result<bool, ExecutionError> {
        Ok(self.ordered_draw_occurrences()?.iter().any(|record| {
            record
                .event
                .downcast::<CardsDrawnEvent>()
                .is_some_and(|draw| draw.player == player && !draw.cards.is_empty())
        }))
    }

    /// The power of creatures this player actually declared as attackers in
    /// one combat, using the immutable event snapshots. Later power changes,
    /// control changes, leaving the battlefield, or token disappearance do
    /// not change that fact. Put-onto-the-battlefield-attacking creatures
    /// produce no declaration events and therefore do not contribute.
    pub fn declared_attack_power_in_combat(&self, combat_phase: u32, player: PlayerId) -> i64 {
        let mut seen = HashSet::new();
        self.projected_records()
            .filter_map(|record| {
                let attack = record.event.downcast::<CreatureAttackedEvent>()?;
                let snapshot = record.object_snapshot.as_ref()?;
                (attack.combat_phase == Some(combat_phase)
                    && snapshot.controller == player
                    && seen.insert(attack.attacker))
                .then_some(i64::from(snapshot.power.unwrap_or(0)))
            })
            .fold(0i64, i64::saturating_add)
    }

    pub fn remove_staged_event(&mut self, provenance: ProvNodeId) {
        if provenance == ProvNodeId::default() {
            return;
        }
        self.staged_event_records.remove_provenance(provenance);
    }

    pub fn stage_event(
        &mut self,
        event: &TriggerEvent,
        object_snapshot: Option<ObjectSnapshot>,
        source_snapshot: Option<ObjectSnapshot>,
    ) {
        // Republishing an observation already committed to history must not
        // create a second staged copy of the same physical event.
        if self.event_records.contains_occurrence(event.occurrence_key()) {
            return;
        }
        let completed = self
            .staged_event_records
            .occurrence_records(event.occurrence_key())
            .find(|record| record.event.completed_action_provenance().is_some())
            .cloned();
        let (event, object_snapshot, source_snapshot) = match completed {
            Some(record) => (
                event.with_completed_action_receipt(&record.event),
                record.object_snapshot,
                record.source_snapshot,
            ),
            None => (event.clone(), object_snapshot, source_snapshot),
        };
        self.staged_event_records.remove_occurrence(event.occurrence_key());
        self.remove_staged_event(event.provenance());
        let record = Arc::new(TurnEventRecord {
            event,
            object_snapshot,
            source_snapshot,
        });
        self.retain_draw_occurrence(record.clone(), true);
        self.staged_event_records.push_shared(record);
    }

    pub fn record_event(
        &mut self,
        event: &TriggerEvent,
        object_snapshot: Option<ObjectSnapshot>,
        source_snapshot: Option<ObjectSnapshot>,
    ) {
        // Publication may receive an alias created before completion. Retain
        // the staged owner's frozen payload instead of downgrading its receipt.
        let completed = self
            .staged_event_records
            .occurrence_records(event.occurrence_key())
            .find(|record| record.event.completed_action_provenance().is_some())
            .cloned();
        let (event, object_snapshot, source_snapshot) = match completed {
            Some(record) => (
                event.with_completed_action_receipt(&record.event),
                record.object_snapshot,
                record.source_snapshot,
            ),
            None => (event.clone(), object_snapshot, source_snapshot),
        };
        self.staged_event_records.remove_occurrence(event.occurrence_key());
        self.remove_staged_event(event.provenance());
        if self.event_records.contains_occurrence(event.occurrence_key()) {
            return;
        }
        self.turn_counters.increment_event_kind(event.kind());
        if let Some(cast) = event.downcast::<SpellCastEvent>() {
            let cast_count = self.spells_cast_this_game.entry(cast.caster).or_insert(0);
            *cast_count = cast_count.saturating_add(1);
        }
        let record = Arc::new(TurnEventRecord {
            event,
            object_snapshot,
            source_snapshot,
        });
        self.retain_draw_occurrence(record.clone(), true);
        self.event_records.push_shared(record);
    }

    pub fn event_kind_count(&self, kind: EventKind) -> u32 {
        self.turn_counters
            .get(&crate::game_state::TurnCounterKey::EventKind(kind))
            .saturating_add(
                self.staged_event_records
                    .iter()
                    .filter(|record| record.event.kind() == kind)
                    .count() as u32,
            )
    }

    pub fn player_counter_is_locked_this_turn(
        &self,
        player: PlayerId,
        counter_type: crate::object::CounterType,
    ) -> bool {
        self.player_counter_locks_this_turn
            .contains(&(player, counter_type))
    }

    pub fn lock_player_counter_for_turn(
        &mut self,
        player: PlayerId,
        counter_type: crate::object::CounterType,
    ) {
        self.player_counter_locks_this_turn
            .insert((player, counter_type));
    }

    pub fn total_spells_cast_this_turn(&self) -> u32 {
        self.projected_records()
            .filter(|record| record.event.downcast::<SpellCastEvent>().is_some())
            .count() as u32
    }

    /// Pre-change snapshots of every object that left the battlefield this
    /// turn and went to `to` (any zone when `None`). A simultaneous batch
    /// record ("destroy all", devour) contributes each of its objects
    /// (CR 700.4, 603.6c), not only its first one.
    fn battlefield_departure_snapshots(
        &self,
        to: Option<Zone>,
    ) -> impl Iterator<Item = &crate::snapshot::ObjectSnapshot> + '_ {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<ZoneChangeEvent>())
            .filter(move |event| {
                event.from == Zone::Battlefield && to.is_none_or(|zone| event.to == zone)
            })
            .flat_map(|event| event.snapshots().iter())
    }

    /// "Note the mana value of each card as it's put into exile. ... the
    /// greatest number noted for it this turn" (Bell Borca): the greatest
    /// mana value among cards put into exile this turn while the battlefield
    /// object `source` existed. A source that entered this turn only noted
    /// cards exiled after that entry (CR 400.7: an earlier object noted
    /// nothing for it). Each card's value is read as it is in exile.
    pub fn greatest_mana_value_exiled_this_turn_since_entry(&self, source: ObjectId) -> u32 {
        let records = self.projected_records().collect::<Vec<_>>();
        let start = records
            .iter()
            .rposition(|record| {
                record.event.downcast::<ZoneChangeEvent>().is_some_and(|event| {
                    event.is_etb() && event.result_objects.contains(&source)
                })
            })
            .map_or(0, |index| index + 1);
        records[start..]
            .iter()
            .filter_map(|record| record.event.downcast::<ZoneChangeEvent>())
            .filter(|event| event.to == Zone::Exile && event.from != Zone::Exile)
            // CR 607.2e: only cards exiled while `source` existed were noted
            // for it. Object IDs are allocated monotonically, so an exiled
            // card whose new identity predates the source was exiled earlier
            // (this also covers a source with no recorded entry event).
            .filter(|event| {
                event.result_objects.is_empty()
                    || event.result_objects.iter().any(|id| *id > source)
            })
            .flat_map(|event| {
                if event.destination_snapshots.is_empty() {
                    event.snapshots().iter()
                } else {
                    event.destination_snapshots.iter()
                }
            })
            .filter(|snapshot| !snapshot.is_token)
            .map(|snapshot| snapshot.mana_value())
            .max()
            .unwrap_or(0)
    }

    pub fn total_creatures_died_this_turn(&self) -> u32 {
        self.battlefield_departure_snapshots(Some(Zone::Graveyard))
            .filter(|snapshot| snapshot.card_types.contains(&CardType::Creature))
            .count() as u32
    }

    pub fn creatures_died_under_controller(&self, player: PlayerId) -> u32 {
        self.battlefield_departure_snapshots(Some(Zone::Graveyard))
            .filter(|snapshot| {
                snapshot.controller == player && snapshot.card_types.contains(&CardType::Creature)
            })
            .count() as u32
    }

    pub fn cards_drawn_by_player(&self, player: PlayerId) -> u32 {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<CardsDrawnEvent>())
            .filter(|event| event.player == player)
            .map(CardsDrawnEvent::amount)
            .fold(0u32, u32::saturating_add)
    }

    pub(crate) fn cards_drawn_matching_players_wide(
        &self,
        matches_player: impl Fn(PlayerId) -> bool,
    ) -> Result<i64, ExecutionError> {
        checked_draw_history_total(
            self.projected_records()
                .filter_map(|record| record.event.downcast::<CardsDrawnEvent>())
                .filter(|event| matches_player(event.player))
                .map(|event| event.cards.len()),
        )
    }

    pub(crate) fn max_cards_drawn_for_players_wide(
        &self,
        players: &[PlayerId],
    ) -> Result<i64, ExecutionError> {
        let mut maximum = None;
        for player in players {
            let count = self.cards_drawn_matching_players_wide(|id| id == *player)?;
            maximum = Some(maximum.map_or(count, |previous: i64| previous.max(count)));
        }
        maximum.ok_or_else(|| {
            ExecutionError::UnresolvableValue(
                "MaxCardsDrawnThisTurn requires a matching player".into(),
            )
        })
    }

    pub fn cards_discarded_by_player(&self, player: PlayerId) -> u32 {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<CardDiscardedEvent>())
            .filter(|event| event.player == player)
            .count() as u32
    }

    pub fn total_cards_discarded_for_players(&self, players: &[PlayerId]) -> u32 {
        players
            .iter()
            .map(|player| self.cards_discarded_by_player(*player))
            .fold(0u32, u32::saturating_add)
    }

    pub fn total_attractions_visited_for_players(&self, players: &[PlayerId]) -> u32 {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<KeywordActionEvent>())
            .filter(|event| {
                event.action == KeywordActionKind::VisitAttraction
                    && players.contains(&event.player)
            })
            .map(|event| event.amount)
            .fold(0u32, u32::saturating_add)
    }

    /// The latest actual draw, not the latest attempted draw. Empty/replaced
    /// draws contribute no identity. Preserve this historical identity even if
    /// its current object later leaves Hand; consumers must not choose an older
    /// draw as a substitute.
    pub fn last_card_drawn_by_player(&self, player: PlayerId) -> Option<ObjectId> {
        self.projected_records()
            .rev()
            .filter_map(|record| record.event.downcast::<CardsDrawnEvent>())
            .filter(|event| event.player == player)
            .find_map(|event| event.cards.last().copied())
    }

    pub fn object_was_drawn_this_turn(&self, object: ObjectId) -> bool {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<CardsDrawnEvent>())
            .any(|event| event.cards.contains(&object))
    }

    pub fn max_cards_drawn_for_players(&self, players: &[PlayerId]) -> u32 {
        players
            .iter()
            .map(|player| self.cards_drawn_by_player(*player))
            .max()
            .unwrap_or(0)
    }

    pub fn max_die_rolls_for_players(&self, players: &[PlayerId]) -> u32 {
        players
            .iter()
            .map(|player| self.completed_die_roll_count(*player))
            .max()
            .unwrap_or(0)
    }

    /// Spells `player` has cast this game, counting only completed casts.
    pub fn spells_cast_by_player_this_game(&self, player: PlayerId) -> u32 {
        self.spells_cast_this_game
            .get(&player)
            .copied()
            .unwrap_or(0)
    }

    pub fn spells_cast_by_player(&self, player: PlayerId) -> u32 {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<SpellCastEvent>())
            .filter(|event| event.caster == player)
            .count() as u32
    }

    pub fn total_spells_cast_for_players(&self, players: &[PlayerId]) -> u32 {
        players
            .iter()
            .map(|player| self.spells_cast_by_player(*player))
            .fold(0u32, u32::saturating_add)
    }

    pub fn any_spell_was_cast_this_turn(&self) -> bool {
        self.projected_records()
            .any(|record| record.event.downcast::<SpellCastEvent>().is_some())
    }

    /// The zone the object with this stable identity was most recently cast
    /// from this turn, if it was cast this turn.
    pub fn latest_cast_zone(&self, stable_id: StableId) -> Option<Zone> {
        self.latest_cast_event(stable_id).map(|cast| cast.from_zone)
    }

    pub(crate) fn latest_cast_event(&self, stable_id: StableId) -> Option<&SpellCastEvent> {
        self.projected_records().rev().find_map(|record| {
            let cast = record.event.downcast::<SpellCastEvent>()?;
            cast.snapshot.as_ref().or(record.object_snapshot.as_ref())
                .is_some_and(|snapshot| snapshot.stable_id == stable_id)
                .then_some(cast)
        })
    }

    /// Whether the object with this stable identity entered the battlefield
    /// from `zone` this turn.
    pub fn object_entered_battlefield_from_zone(&self, stable_id: StableId, zone: Zone) -> bool {
        self.projected_records().any(|record| {
            record.event.downcast::<crate::events::zones::ZoneChangeEvent>().is_some_and(|change| {
                change.from == zone && change.to == Zone::Battlefield
                    && (change.snapshots().iter().any(|snapshot| snapshot.stable_id == stable_id)
                        || record.object_snapshot.as_ref().is_some_and(|snapshot| snapshot.stable_id == stable_id))
            })
        })
    }

    /// Whether the object with this stable identity was cast from `zone` this turn.
    pub fn object_was_cast_from_zone(&self, stable_id: StableId, zone: Zone) -> bool {
        self.object_was_cast_from_zone_by(stable_id, zone, None)
    }

    /// Whether the object with this stable identity was cast from `zone` this
    /// turn by `caster` (any caster when `None`).
    pub fn object_was_cast_from_zone_by(
        &self,
        stable_id: StableId,
        zone: Zone,
        caster: Option<PlayerId>,
    ) -> bool {
        self.projected_records().any(|record| {
            let Some(cast) = record.event.downcast::<SpellCastEvent>() else {
                return false;
            };
            cast.from_zone == zone
                && caster.is_none_or(|caster| cast.caster == caster)
                && cast
                    .snapshot
                    .as_ref()
                    .or(record.object_snapshot.as_ref())
                    .is_some_and(|snapshot| snapshot.stable_id == stable_id)
        })
    }

    pub fn total_life_gained_for_players(&self, players: &[PlayerId]) -> u32 {
        crate::incremental::note_life_read();
        self.projected_records()
            .filter_map(|record| record.event.downcast::<LifeGainEvent>())
            .filter(|event| players.contains(&event.player))
            .map(|event| event.amount)
            .fold(0u32, u32::saturating_add)
    }

    pub fn total_life_lost_for_players(&self, players: &[PlayerId]) -> u32 {
        crate::incremental::note_life_read();
        self.projected_records()
            .filter_map(|record| record.event.downcast::<LifeLossEvent>())
            .filter(|event| players.contains(&event.player))
            .map(|event| event.amount)
            .fold(0u32, u32::saturating_add)
    }

    pub fn total_noncombat_damage_to_players(&self, players: &[PlayerId]) -> u32 {
        crate::incremental::note_life_read();
        self.projected_records()
            .filter_map(|record| record.event.downcast::<DamageEvent>())
            .filter(|event| !event.is_combat)
            .filter_map(|event| match event.target {
                crate::events::DamageTarget::Player(player) if players.contains(&player) => {
                    Some(event.amount)
                }
                _ => None,
            })
            .fold(0u32, u32::saturating_add)
    }

    pub fn total_noncombat_damage_dealt_by_sources_controlled_by(
        &self,
        players: &[PlayerId],
        colors: Option<ColorSet>,
    ) -> u32 {
        self.projected_records()
            .filter_map(|record| {
                let damage = record.event.downcast::<DamageEvent>()?;
                if damage.is_combat {
                    return None;
                }
                let source = record.source_snapshot.as_ref()?;
                if !players.contains(&source.controller) {
                    return None;
                }
                if let Some(colors) = colors
                    && source.colors.intersection(colors).is_empty()
                {
                    return None;
                }
                Some(damage.amount)
            })
            .fold(0u32, u32::saturating_add)
    }

    pub fn total_combat_damage_to_player(&self, player: PlayerId) -> u32 {
        crate::incremental::note_life_read();
        self.projected_records()
            .filter_map(|record| record.event.downcast::<DamageEvent>())
            .filter(|event| event.is_combat)
            .filter_map(|event| match event.target {
                crate::events::DamageTarget::Player(pid) if pid == player => Some(event.amount),
                _ => None,
            })
            .fold(0u32, u32::saturating_add)
    }

    pub fn total_damage_to_player(&self, player: PlayerId) -> u32 {
        crate::incremental::note_life_read();
        self.projected_records()
            .filter_map(|record| record.event.downcast::<DamageEvent>())
            .filter_map(|event| match event.target {
                crate::events::DamageTarget::Player(pid) if pid == player => Some(event.amount),
                _ => None,
            })
            .fold(0u32, u32::saturating_add)
    }

    pub fn total_damage_to_players(&self, players: &[PlayerId]) -> u32 {
        crate::incremental::note_life_read();
        players
            .iter()
            .map(|player| self.total_damage_to_player(*player))
            .fold(0u32, u32::saturating_add)
    }

    pub fn total_creature_damage_to_player(&self, player: PlayerId) -> u32 {
        crate::incremental::note_life_read();
        self.projected_records()
            .filter_map(|record| {
                let damage = record.event.downcast::<DamageEvent>()?;
                match damage.target {
                    crate::events::DamageTarget::Player(pid) if pid == player => {
                        let source_is_creature =
                            record.source_snapshot.as_ref().is_some_and(|snapshot| {
                                snapshot.card_types.contains(&CardType::Creature)
                            });
                        source_is_creature.then_some(damage.amount)
                    }
                    _ => None,
                }
            })
            .fold(0u32, u32::saturating_add)
    }

    /// How many different creatures dealt damage to `player` this turn
    /// ("if you've been dealt damage by two or more creatures this turn",
    /// Inferno Trap). One creature dealing damage in both combat damage
    /// steps (first strike and double strike) counts once.
    pub fn distinct_creatures_that_dealt_damage_to_player(&self, player: PlayerId) -> u32 {
        crate::incremental::note_life_read();
        let mut sources = HashSet::new();
        for record in self.projected_records() {
            let Some(damage) = record.event.downcast::<DamageEvent>() else {
                continue;
            };
            if damage.amount == 0
                || !matches!(damage.target, crate::events::DamageTarget::Player(pid) if pid == player)
            {
                continue;
            }
            let source_is_creature = record
                .source_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.card_types.contains(&CardType::Creature));
            if source_is_creature {
                sources.insert(damage.source);
            }
        }
        u32::try_from(sources.len()).unwrap_or(u32::MAX)
    }

    pub fn player_was_dealt_damage_this_turn(&self, player: PlayerId) -> bool {
        crate::incremental::note_life_read();
        self.total_damage_to_player(player) > 0
    }

    pub fn player_was_dealt_combat_damage_by_creature_subtype_this_turn(
        &self,
        players: &[PlayerId],
        subtype: Subtype,
    ) -> bool {
        self.projected_records().any(|record| {
            let Some(event) = record.event.downcast::<DamageEvent>() else {
                return false;
            };
            if !event.is_combat || event.amount == 0 {
                return false;
            }
            match event.target {
                crate::events::DamageTarget::Player(player) if players.contains(&player) => {}
                _ => return false,
            }

            record
                .source_snapshot
                .as_ref()
                .or(record.object_snapshot.as_ref())
                .is_some_and(|snapshot| {
                    snapshot.card_types.contains(&CardType::Creature)
                        && snapshot.subtypes.contains(&subtype)
                })
        })
    }

    pub fn player_lost_life_this_turn(&self, player: PlayerId) -> bool {
        crate::incremental::note_life_read();
        self.projected_records()
            .filter_map(|record| record.event.downcast::<LifeLossEvent>())
            .any(|event| event.player == player && event.amount > 0)
    }

    pub fn creatures_entered_under_controller(&self, player: PlayerId) -> u32 {
        let mut entered = std::collections::HashSet::new();
        for record in self.projected_records() {
            if let Some(event) = record.event.downcast::<EnterBattlefieldEvent>() {
                if record.object_snapshot.as_ref().is_some_and(|snapshot| {
                    snapshot.controller == player
                        && snapshot.card_types.contains(&CardType::Creature)
                }) {
                    entered.insert(event.object);
                }
            } else if let Some(event) = record.event.downcast::<ZoneChangeEvent>()
                && event.is_etb()
            {
                let snapshots = if event.destination_snapshots.is_empty() {
                    event.snapshots()
                } else {
                    &event.destination_snapshots
                };
                for (index, snapshot) in snapshots.iter().enumerate() {
                    if snapshot.controller == player
                        && snapshot.card_types.contains(&CardType::Creature)
                    {
                        entered.insert(
                            event
                                .result_objects
                                .get(index)
                                .copied()
                                .unwrap_or(snapshot.object_id),
                        );
                    }
                }
                if snapshots.is_empty()
                    && let Some(snapshot) = record.object_snapshot.as_ref()
                    && snapshot.controller == player
                    && snapshot.card_types.contains(&CardType::Creature)
                {
                    entered.insert(
                        event
                            .result_objects
                            .first()
                            .copied()
                            .unwrap_or(snapshot.object_id),
                    );
                }
            }
        }
        entered
            .len()
            .try_into()
            .expect("creature entry count fits its public carrier")
    }

    pub fn player_had_creature_enter_battlefield_this_turn(&self, player: PlayerId) -> bool {
        self.creatures_entered_under_controller(player) > 0
    }

    pub fn player_had_land_enter_battlefield_this_turn(&self, player: PlayerId) -> bool {
        self.lands_entered_under_controller(player) > 0
    }

    pub fn lands_entered_under_controller(&self, player: PlayerId) -> u32 {
        // One entry can be observed as both an `EnterBattlefieldEvent` and an
        // ETB `ZoneChangeEvent`; count each entered object once. A permanent
        // that re-enters is a new object (CR 400.7) and still counts again.
        let mut seen = HashSet::new();
        self.projected_records()
            .filter(|record| {
                (record.event.downcast::<EnterBattlefieldEvent>().is_some()
                    || record
                        .event
                        .downcast::<ZoneChangeEvent>()
                        .is_some_and(|event| event.is_etb()))
                    && record.object_snapshot.as_ref().is_some_and(|snapshot| {
                        snapshot.controller == player
                            && snapshot.card_types.contains(&CardType::Land)
                            && seen.insert(snapshot.object_id)
                    })
            })
            .count() as u32
    }

    pub fn total_lands_entered_for_players(&self, players: &[PlayerId]) -> u32 {
        players
            .iter()
            .map(|player| self.lands_entered_under_controller(*player))
            .fold(0u32, u32::saturating_add)
    }

    /// Whether this permanent was turned face up during the current turn.
    pub fn object_turned_face_up_this_turn(&self, stable_id: StableId, object: ObjectId) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<crate::events::TurnedFaceUpEvent>()
                .is_some_and(|event| {
                    event.permanent == object
                        || event
                            .snapshot
                            .as_ref()
                            .is_some_and(|snapshot| snapshot.stable_id == stable_id)
                        || record
                            .object_snapshot
                            .as_ref()
                            .is_some_and(|snapshot| snapshot.stable_id == stable_id)
                })
        })
    }

    pub fn object_entered_battlefield_controller_this_turn(
        &self,
        stable_id: StableId,
    ) -> Option<PlayerId> {
        self.projected_records().rev().find_map(|record| {
            let is_entry = record.event.downcast::<EnterBattlefieldEvent>().is_some()
                || record
                    .event
                    .downcast::<ZoneChangeEvent>()
                    .is_some_and(|event| event.is_etb());
            is_entry.then_some(())?;
            record
                .object_snapshot
                .as_ref()
                .filter(|snapshot| snapshot.stable_id == stable_id)
                .map(|snapshot| snapshot.controller)
        })
    }

    pub fn entered_battlefield_snapshots_this_turn(&self) -> Vec<ObjectSnapshot> {
        self.projected_records()
            .filter_map(|record| {
                let is_entry = record.event.downcast::<EnterBattlefieldEvent>().is_some()
                    || record
                        .event
                        .downcast::<ZoneChangeEvent>()
                        .is_some_and(|event| event.is_etb());
                is_entry.then(|| record.object_snapshot.clone()).flatten()
            })
            .collect()
    }

    pub fn object_came_under_controller_this_turn(
        &self,
        stable_id: StableId,
        player: PlayerId,
    ) -> bool {
        if self
            .object_entered_battlefield_controller_this_turn(stable_id)
            .is_some_and(|controller| controller == player)
        {
            return true;
        }

        self.projected_records().rev().any(|record| {
            record
                .event
                .downcast::<ControlChangedEvent>()
                .is_some_and(|event| event.new_controller == player)
                && record
                    .object_snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.stable_id == stable_id)
        })
    }

    pub fn object_was_put_into_graveyard_this_turn(&self, stable_id: StableId) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<ZoneChangeEvent>()
                .is_some_and(|event| {
                    event.to == Zone::Graveyard
                        && record
                            .object_snapshot
                            .as_ref()
                            .is_some_and(|snapshot| snapshot.stable_id == stable_id)
                })
        })
    }

    /// Whether this exact graveyard incarnation arrived this turn, optionally
    /// from a specific zone. Live-card filters must use destination object IDs:
    /// under CR 400.7, leaving and reentering a graveyard creates a new object
    /// that cannot inherit an earlier incarnation's battlefield/library origin.
    /// Stable-ID history queries above intentionally retain historical facts.
    pub fn graveyard_incarnation_entered_this_turn(
        &self,
        object_id: ObjectId,
        from: Option<Zone>,
    ) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<ZoneChangeEvent>()
                .is_some_and(|event| {
                    event.to == Zone::Graveyard
                        && from.is_none_or(|from| event.from == from)
                        && event.destination_objects().contains(&object_id)
                })
        })
    }

    /// Whether this exact graveyard incarnation entered its graveyard since
    /// the current combat phase began (the latest beginning-of-combat event
    /// of this turn). False outside a combat that has begun this turn.
    pub fn graveyard_incarnation_entered_this_combat(&self, object_id: ObjectId) -> bool {
        let mut entered_since = false;
        for record in self.projected_records().rev() {
            if record
                .event
                .downcast::<crate::events::BeginningOfCombatEvent>()
                .is_some()
            {
                return entered_since;
            }
            if record.event.downcast::<ZoneChangeEvent>().is_some_and(|event| {
                event.to == Zone::Graveyard && event.destination_objects().contains(&object_id)
            }) {
                entered_since = true;
            }
        }
        false
    }

    /// Mill is a keyword action, not every library-to-graveyard movement.
    /// Destination IDs reject a later incarnation that returned to the graveyard.
    pub fn graveyard_incarnation_was_milled_this_turn(&self, object_id: ObjectId) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<crate::events::other::CardMilledEvent>()
                .is_some_and(|event| {
                    event.card == object_id
                        && event
                            .snapshot
                            .as_ref()
                            .is_some_and(|snapshot| snapshot.zone == Zone::Graveyard)
                })
        })
    }

    /// Counts the number of times a player descended this turn.
    ///
    /// Descend looks at the card's last known characteristics and owner when it
    /// moved, so the result remains true even if the card later leaves the
    /// graveyard. Tokens do not count because they are permanents, not
    /// permanent cards.
    pub fn player_descended_count_this_turn(&self, player: PlayerId) -> u32 {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<ZoneChangeEvent>())
            .filter(|event| event.to == Zone::Graveyard && event.from != Zone::Graveyard)
            .flat_map(|event| {
                // CR 700.11: judge the card as it is in the graveyard; a spell
                // copy never arrives there as a card.
                if event.destination_snapshots.is_empty() {
                    event.snapshots.iter()
                } else {
                    event.destination_snapshots.iter()
                }
            })
            .filter(|snapshot| snapshot.owner == player && snapshot_is_permanent_card(snapshot))
            .count() as u32
    }

    /// Cards (not tokens) put into `player`'s graveyard from anywhere this
    /// turn, counted when they moved even if they have since left.
    pub fn cards_put_into_graveyard_count_this_turn(&self, player: PlayerId) -> u32 {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<ZoneChangeEvent>())
            .filter(|event| event.to == Zone::Graveyard)
            .flat_map(|event| event.snapshots.iter())
            .filter(|snapshot| snapshot.owner == player && snapshot_is_card(snapshot))
            .count() as u32
    }

    pub fn object_was_put_into_graveyard_from_battlefield_this_turn(
        &self,
        stable_id: StableId,
    ) -> bool {
        self.object_was_put_into_graveyard_from_zone_this_turn(stable_id, Zone::Battlefield)
    }

    pub fn object_was_put_into_graveyard_from_zone_this_turn(
        &self,
        stable_id: StableId,
        from: Zone,
    ) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<ZoneChangeEvent>()
                .is_some_and(|event| {
                    event.from == from
                        && event.to == Zone::Graveyard
                        && record
                            .object_snapshot
                            .as_ref()
                            .is_some_and(|snapshot| snapshot.stable_id == stable_id)
                })
        })
    }

    /// Last known information of `object` as it left its zone this turn.
    ///
    /// Object ids are not reused across zone changes, so the latest zone
    /// change that moved `object` holds the snapshot taken right before it
    /// moved (CR 608.2h). Used for an ability that triggered while its source
    /// was still there and is put on the stack after the source left.
    pub fn departed_object_snapshot(&self, object: ObjectId) -> Option<&ObjectSnapshot> {
        self.projected_records().rev().find_map(|record| {
            let event = record.event.downcast::<ZoneChangeEvent>()?;
            if !event.objects.contains(&object) {
                return None;
            }
            event
                .snapshots()
                .iter()
                .find(|snapshot| snapshot.object_id == object)
        })
    }

    /// A true departure receipt for an exact object incarnation. Phasing does
    /// not make a new object or freeze later noncopiable choices on that object.
    pub fn source_departure_snapshot(&self, object: ObjectId) -> Option<&ObjectSnapshot> {
        self.projected_records()
            .rev()
            .find_map(|record| record.event.source_departure_snapshot(object))
    }

    /// Characteristics immediately before this source left its zone, left the
    /// game, or phased out this turn. Timed programs can outlive these transitions.
    pub fn source_last_known_snapshot(&self, object: ObjectId) -> Option<&ObjectSnapshot> {
        self.projected_records()
            .rev()
            .find_map(|record| record.event.source_last_known_snapshot(object))
    }

    /// Whether this object fought this turn (CR 701.14): a fight keyword
    /// action names each fighter as its source.
    pub fn object_fought_this_turn(&self, object_id: ObjectId, stable_id: StableId) -> bool {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<KeywordActionEvent>())
            .filter(|event| event.action == KeywordActionKind::Fight)
            .any(|event| match event.snapshot.as_ref() {
                Some(snapshot) => snapshot.stable_id == stable_id,
                None => event.source == object_id,
            })
    }

    pub fn object_was_surveilled_this_turn(&self, stable_id: StableId) -> bool {
        self.any_surveilled_this_turn(|snapshot| snapshot.stable_id == stable_id)
    }

    pub(crate) fn incarnation_was_surveilled_this_turn(&self, object_id: ObjectId) -> bool {
        self.any_surveilled_this_turn(|snapshot| snapshot.object_id == object_id)
    }

    fn any_surveilled_this_turn(&self, matches: impl Fn(&ObjectSnapshot) -> bool) -> bool {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<KeywordActionEvent>())
            .filter(|event| event.action == KeywordActionKind::Surveil)
            .any(|event| {
                event
                    .object_tags
                    .get(crate::tag::SURVEILLED_THIS_TURN_TAG)
                    .is_some_and(|snapshots| snapshots.iter().any(&matches))
            })
    }

    pub fn object_was_discarded_or_cycled_by_this_turn(
        &self,
        object_id: ObjectId,
        game: &GameState,
        player: PlayerId,
    ) -> bool {
        // Discard history may find the object created by that hand departure,
        // but must not follow the physical card through later zone changes.
        // CR 400.7k also follows the single public-zone move made by
        // the madness trigger when the discarded card was not cast.
        let matches_arrival = |id: &ObjectId| {
            *id == object_id || game.madness_public_arrival(*id) == Some(object_id)
        };
        let is_discard_result = |hand_id: ObjectId| {
            object_id == hand_id
                || self.projected_records().any(|record| {
                    record
                        .event
                        .downcast::<ZoneChangeEvent>()
                        .is_some_and(|event| {
                            event.from == Zone::Hand
                                && event
                                    .snapshots()
                                    .iter()
                                    .any(|snapshot| snapshot.object_id == hand_id)
                                && if event.result_objects.is_empty() {
                                    event.objects.iter().any(matches_arrival)
                                } else {
                                    event.result_objects.iter().any(matches_arrival)
                                }
                        })
                })
        };
        self.projected_records().any(|record| {
            if let Some(event) = record.event.downcast::<CardDiscardedEvent>() {
                return event.player == player && is_discard_result(event.card);
            }
            record
                .event
                .downcast::<KeywordActionEvent>()
                .is_some_and(|event| {
                    event.action == KeywordActionKind::Cycle
                        && event.player == player
                        && is_discard_result(event.source)
                })
        })
    }

    pub fn player_was_dealt_damage_by_creature_this_turn(&self, player: PlayerId) -> bool {
        crate::incremental::note_life_read();
        self.total_creature_damage_to_player(player) > 0
    }

    // These predicates ask about an object incarnation, not a physical card.
    // A zone change creates a new source even if its StableId is retained.
    pub fn source_dealt_combat_damage_to_player_this_turn(
        &self,
        source: ObjectId,
        _source_stable_id: Option<StableId>,
    ) -> bool {
        self.projected_records().any(|record| {
            record.event.downcast::<DamageEvent>().is_some_and(|event| {
                event.is_combat
                    && event.amount > 0
                    && matches!(event.target, crate::events::DamageTarget::Player(_))
                    && event.source == source
            })
        })
    }

    /// The object dealt damage to anything this turn (active voice:
    /// "target creature that dealt damage this turn").
    pub fn source_dealt_damage_this_turn(
        &self,
        source: ObjectId,
        _source_stable_id: Option<StableId>,
    ) -> bool {
        crate::incremental::note_life_read();
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<DamageEvent>()
                .is_some_and(|event| event.amount > 0 && event.source == source)
        })
    }

    pub fn source_dealt_damage_to_player_this_turn(
        &self,
        source: ObjectId,
        source_stable_id: Option<StableId>,
        player: PlayerId,
    ) -> bool {
        crate::incremental::note_life_read();
        self.source_dealt_damage_to_player_this_turn_matching(
            source,
            source_stable_id,
            player,
            false,
        )
    }

    pub fn source_dealt_damage_to_player_this_turn_matching(
        &self,
        source: ObjectId,
        _source_stable_id: Option<StableId>,
        player: PlayerId,
        combat_only: bool,
    ) -> bool {
        crate::incremental::note_life_read();
        self.projected_records().any(|record| {
            record.event.downcast::<DamageEvent>().is_some_and(|event| {
                event.amount > 0
                    && (!combat_only || event.is_combat)
                    && matches!(
                        event.target,
                        crate::events::DamageTarget::Player(pid) if pid == player
                    )
                    && event.source == source
            })
        })
    }

    fn combat_damage_source_qualified_this_turn(
        &self,
        qualifies: impl Fn(&ObjectSnapshot) -> bool,
    ) -> Result<bool, crate::effects::ExecutionError> {
        let mut missing_source = false;
        for record in self.projected_records() {
            let Some(event) = record.event.downcast::<DamageEvent>() else {
                continue;
            };
            if !event.is_combat
                || event.amount == 0
                || !matches!(event.target, crate::events::DamageTarget::Player(_))
            {
                continue;
            }
            let snapshot = record
                .source_snapshot
                .as_ref()
                .filter(|snapshot| snapshot.object_id == event.source)
                .or_else(|| {
                    record
                        .object_snapshot
                        .as_ref()
                        .filter(|snapshot| snapshot.object_id == event.source)
                });
            let Some(snapshot) = snapshot else {
                missing_source = true;
                continue;
            };
            if qualifies(snapshot) {
                return Ok(true);
            }
        }
        if missing_source {
            Err(crate::effects::ExecutionError::IncompleteEvidence(
                "combat qualification is missing event-time source characteristics".into(),
            ))
        } else {
            Ok(false)
        }
    }

    pub fn player_dealt_combat_damage_to_player_with_subtype_this_turn(
        &self,
        dealer: PlayerId,
        subtype: Subtype,
        game: &GameState,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.combat_damage_source_qualified_this_turn(|snapshot| {
            snapshot.controller == dealer
                && snapshot.card_types.contains(&CardType::Creature)
                && snapshot_had_subtype(snapshot, subtype, game)
        })
    }

    /// Prowl checks the event-time source against all current creature types
    /// of the proposed spell. Source departure cannot erase the damage fact.
    pub fn player_dealt_combat_damage_to_player_with_any_subtype_this_turn(
        &self,
        dealer: PlayerId,
        subtypes: &[Subtype],
        game: &GameState,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.combat_damage_source_qualified_this_turn(|snapshot| {
            snapshot.controller == dealer
                && subtypes
                    .iter()
                    .any(|subtype| snapshot_had_subtype(snapshot, *subtype, game))
        })
    }

    pub fn player_dealt_combat_damage_to_player_with_subtype_or_commander_this_turn(
        &self,
        dealer: PlayerId,
        subtype: Subtype,
        game: &GameState,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.combat_damage_source_qualified_this_turn(|snapshot| {
            snapshot.controller == dealer
                && snapshot.card_types.contains(&CardType::Creature)
                && (snapshot_had_subtype(snapshot, subtype, game) || snapshot.is_commander)
        })
    }

    pub fn creature_was_damaged_by_source_this_turn(
        &self,
        creature: ObjectId,
        source: ObjectId,
    ) -> bool {
        self.creature_was_damaged_by_source_identity_this_turn(creature, None, source, None)
    }

    pub fn creature_was_damaged_by_source_identity_this_turn(
        &self,
        creature: ObjectId,
        creature_stable_id: Option<StableId>,
        source: ObjectId,
        source_stable_id: Option<StableId>,
    ) -> bool {
        // CR 400.7: the stable-identity fallback must not reach damage dealt
        // to an earlier incarnation. Only records after the creature's current
        // battlefield entry this turn may match through it (Kumano's Pupils:
        // a bounced and recast Pillarfield Ox is a new object).
        let incarnation_start = self
            .projected_records()
            .enumerate()
            .filter(|(_, record)| {
                let entered_by_event = record
                    .event
                    .downcast::<EnterBattlefieldEvent>()
                    .map(|event| event.object == creature)
                    .or_else(|| {
                        record
                            .event
                            .downcast::<ZoneChangeEvent>()
                            .filter(|event| event.is_etb())
                            .map(|event| event.result_objects.contains(&creature))
                    });
                match entered_by_event {
                    Some(true) => true,
                    Some(false) => record
                        .object_snapshot
                        .as_ref()
                        .is_some_and(|snapshot| snapshot.object_id == creature),
                    None => false,
                }
            })
            .map(|(index, _)| index)
            .last();
        self.projected_records().enumerate().any(|(index, record)| {
            record.event.downcast::<DamageEvent>().is_some_and(|event| {
                let target_matches = match event.target {
                    crate::events::DamageTarget::Object(target) if target == creature => true,
                    crate::events::DamageTarget::Object(_) => {
                        incarnation_start.is_none_or(|start| index > start)
                            && creature_stable_id.is_some_and(|stable_id| {
                            event
                                .target_snapshot
                                .as_ref()
                                .is_some_and(|snapshot| snapshot.stable_id == stable_id)
                        })
                    }
                    crate::events::DamageTarget::Player(_) => false,
                };
                let source_matches = event.source == source
                    || source_stable_id.is_some_and(|stable_id| {
                        record
                            .source_snapshot
                            .as_ref()
                            .or(record.object_snapshot.as_ref())
                            .is_some_and(|snapshot| snapshot.stable_id == stable_id)
                    });
                target_matches && source_matches && event.amount > 0
            })
        })
    }

    pub fn creature_was_damaged_by_source_attached_to_this_turn(
        &self,
        creature: ObjectId,
        creature_stable_id: Option<StableId>,
        attachment_source: ObjectId,
    ) -> bool {
        self.projected_records().any(|record| {
            record.event.downcast::<DamageEvent>().is_some_and(|event| {
                let target_matches = match event.target {
                    crate::events::DamageTarget::Object(target) if target == creature => true,
                    crate::events::DamageTarget::Object(_) => {
                        creature_stable_id.is_some_and(|stable_id| {
                            event
                                .target_snapshot
                                .as_ref()
                                .is_some_and(|snapshot| snapshot.stable_id == stable_id)
                        })
                    }
                    crate::events::DamageTarget::Player(_) => false,
                };
                let source_was_attached = record
                    .object_snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.attachments.contains(&attachment_source));
                target_matches && source_was_attached && event.amount > 0
            })
        })
    }

    pub fn creature_was_damaged_this_turn(&self, creature: ObjectId) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<DamageEvent>()
                .is_some_and(|event| {
                    matches!(event.target, crate::events::DamageTarget::Object(target) if target == creature)
                        && event.amount > 0
                })
        })
    }

    pub fn creature_was_blocked_this_turn(&self, creature: ObjectId) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<crate::events::CreatureBecameBlockedEvent>()
                .is_some_and(|event| event.attacker == creature)
                || record
                    .event
                    .downcast::<CreatureBlockedEvent>()
                    .is_some_and(|event| event.attacker == creature)
        })
    }

    /// Retained declaration events outlive removal from combat, but not the
    /// exact object incarnation or combat phase. Missing phase evidence cannot
    /// silently turn an earlier combat into the current one.
    /// Whether `creature` was declared as an attacker in `combat_phase`;
    /// `None` when a retained declaration lacks its combat phase.
    pub fn creature_attacked_in_combat(
        &self,
        creature: ObjectId,
        combat_phase: u32,
    ) -> Option<bool> {
        let mut missing_phase = false;
        for record in self.projected_records() {
            let Some(event) = record.event.downcast::<CreatureAttackedEvent>() else {
                continue;
            };
            if event.attacker != creature {
                continue;
            }
            match event.combat_phase {
                Some(phase) if phase == combat_phase => return Some(true),
                None => missing_phase = true,
                _ => {}
            }
        }
        (!missing_phase).then_some(false)
    }

    pub fn creature_attacked_or_blocked_in_combat(
        &self,
        creature: ObjectId,
        combat_phase: u32,
    ) -> Option<bool> {
        let mut missing_phase = false;
        for record in self.projected_records() {
            let phase = if let Some(event) = record.event.downcast::<CreatureAttackedEvent>() {
                (event.attacker == creature).then_some(event.combat_phase)
            } else if let Some(event) = record.event.downcast::<CreatureBlockedEvent>() {
                (event.blocker == creature).then_some(event.combat_phase)
            } else {
                None
            };
            match phase {
                Some(Some(phase)) if phase == combat_phase => return Some(true),
                Some(None) => missing_phase = true,
                _ => {}
            }
        }
        (!missing_phase).then_some(false)
    }

    pub fn creature_blocked_this_turn(&self, creature: ObjectId) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<CreatureBlockedEvent>()
                .is_some_and(|event| event.blocker == creature)
        })
    }

    pub fn creature_was_blocked_by_this_turn(&self, attacker: ObjectId, blocker: ObjectId) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<CreatureBlockedEvent>()
                .is_some_and(|event| event.attacker == attacker && event.blocker == blocker)
        })
    }

    /// Every creature declared as blocking `attacker` in `combat_phase`
    /// (declarations missing their phase count as this combat's).
    pub fn blockers_of_in_combat(&self, attacker: ObjectId, combat_phase: u32) -> Vec<ObjectId> {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<CreatureBlockedEvent>())
            .filter(|event| {
                event.attacker == attacker
                    && event.combat_phase.is_none_or(|phase| phase == combat_phase)
            })
            .map(|event| event.blocker)
            .collect()
    }

    /// Current-combat LKI for a source that left after an ability triggered.
    /// The object IDs deliberately remain the declaration identities, so a
    /// leave-and-return is not mistaken for the creature from that combat.
    pub fn creature_was_blocked_by_in_combat(
        &self,
        attacker: ObjectId,
        blocker: ObjectId,
        combat_phase: u32,
    ) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<CreatureBlockedEvent>()
                .is_some_and(|event| {
                    event.attacker == attacker
                        && event.blocker == blocker
                        && event.combat_phase.is_none_or(|phase| phase == combat_phase)
                })
        })
    }

    pub fn player_searched_library_this_turn(&self, player: PlayerId) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<SearchLibraryEvent>()
                .is_some_and(|event| event.player == player)
        })
    }

    pub fn player_committed_crime_this_turn(&self, player: PlayerId) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<KeywordActionEvent>()
                .is_some_and(|event| {
                    event.player == player && event.action == KeywordActionKind::CommitCrime
                })
        })
    }

    pub fn completed_coin_flip_count(&self, player: PlayerId) -> u32 {
        self.completed_coin_flips_this_turn
            .get(&player)
            .copied()
            .unwrap_or(0)
    }

    pub(crate) fn check_completed_coin_flip_capacity(
        &self,
        player: PlayerId,
        count: usize,
    ) -> Result<u32, crate::effects::ExecutionError> {
        // Ordinals saturate at the i32 domain the value interpreter reads.
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        Ok(self
            .completed_coin_flip_count(player)
            .saturating_add(count)
            .min(i32::MAX as u32))
    }

    pub(crate) fn record_completed_coin_flips(
        &mut self,
        player: PlayerId,
        count: usize,
    ) -> Result<u32, crate::effects::ExecutionError> {
        let after = self.check_completed_coin_flip_capacity(player, count)?;
        let first = self.completed_coin_flip_count(player).saturating_add(1);
        self.completed_coin_flips_this_turn.insert(player, after);
        Ok(first)
    }

    pub fn completed_die_roll_count(&self, player: PlayerId) -> u32 {
        self.completed_die_rolls_this_turn
            .get(&player)
            .copied()
            .unwrap_or(0)
            .max(self.die_rolls_this_turn.get(&player).map_or(0, Vec::len) as u32)
    }

    /// Commit the whole completed roll batch together, after all reroll/result
    /// choices. Returns its first ordinal; callers preserve each exact result.
    pub(crate) fn check_completed_die_roll_capacity(
        &self,
        player: PlayerId,
        count: usize,
    ) -> Result<(u32, u32), crate::effects::ExecutionError> {
        let before = self.completed_die_roll_count(player);
        // Ordinals saturate at the i32 domain the value interpreter reads.
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        let after = before.saturating_add(count).min(i32::MAX as u32);
        Ok((before, after))
    }

    pub(crate) fn record_completed_die_rolls(
        &mut self,
        player: PlayerId,
        results: &[u32],
        planar: bool,
    ) -> Result<u32, crate::effects::ExecutionError> {
        let (before, after) = self.check_completed_die_roll_capacity(player, results.len())?;
        if !planar {
            let history = self.die_rolls_this_turn.entry(player).or_default();
            history.try_reserve(results.len()).map_err(|_| {
                crate::effects::ExecutionError::ResourceAllocationFailed {
                    resource: "completed die-roll history",
                    requested: results.len(),
                }
            })?;
            history.extend_from_slice(results);
        }
        self.completed_die_rolls_this_turn.insert(player, after);
        Ok(before.saturating_add(1))
    }

    pub fn record_die_roll(&mut self, player: PlayerId, result: u32) {
        self.die_rolls_this_turn
            .entry(player)
            .or_default()
            .push(result);
    }

    pub fn record_die_roll_result_adjustment(
        &mut self,
        source: ObjectId,
        ability: StaticAbilityInstanceId,
    ) {
        self.die_roll_result_adjustments_this_turn
            .insert((source, ability));
    }

    pub fn die_roll_modifier_used_this_turn(
        &self,
        source: ObjectId,
        ability: StaticAbilityInstanceId,
    ) -> bool {
        self.die_roll_result_adjustments_this_turn
            .contains(&(source, ability))
    }

    pub fn die_roll_result_adjusted_this_turn(&self, source: ObjectId) -> bool {
        self.die_roll_result_adjustments_this_turn
            .iter()
            .any(|(used_source, _)| *used_source == source)
    }

    pub fn player_rolled_result_this_turn(&self, player: PlayerId, result: u32) -> bool {
        self.die_rolls_this_turn
            .get(&player)
            .is_some_and(|rolls| rolls.contains(&result))
    }

    /// Whether `permanent` (a battlefield identity) was sacrificed this turn.
    pub fn permanent_was_sacrificed_this_turn(&self, permanent: ObjectId) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<SacrificeEvent>()
                .is_some_and(|event| event.permanent == permanent)
        })
    }

    pub fn player_sacrificed_artifact_this_turn(&self, player: PlayerId) -> bool {
        self.projected_records().any(|record| {
            record
                .event
                .downcast::<SacrificeEvent>()
                .is_some_and(|event| {
                    let sacrificing_player = event
                        .sacrificing_player
                        .or_else(|| event.snapshot.as_ref().map(|snapshot| snapshot.controller));
                    let sacrificed_artifact = event
                        .snapshot
                        .as_ref()
                        .is_some_and(|snapshot| snapshot.card_types.contains(&CardType::Artifact));
                    sacrificing_player == Some(player) && sacrificed_artifact
                })
        })
    }

    pub fn permanents_left_battlefield_under_controller(&self, player: PlayerId) -> u32 {
        self.battlefield_departure_snapshots(None)
            .filter(|snapshot| snapshot.controller == player)
            .count() as u32
    }

    pub fn permanents_left_battlefield_this_turn(&self) -> u32 {
        self.projected_records()
            .filter_map(|record| record.event.downcast::<ZoneChangeEvent>())
            .filter(|event| event.from == Zone::Battlefield)
            .map(|event| event.objects.len().max(event.snapshots().len()).max(1))
            .fold(0u32, |total, count| total.saturating_add(u32::try_from(count).unwrap_or(u32::MAX)))
    }

    pub fn nonland_permanents_left_battlefield_this_turn(&self) -> u32 {
        self.battlefield_departure_snapshots(None)
            .filter(|snapshot| !snapshot.card_types.contains(&CardType::Land))
            .count() as u32
    }

    pub fn spell_was_warped_this_turn(&self) -> bool {
        self.spell_warped_this_turn
    }

    pub fn creatures_left_battlefield_under_controller(&self, player: PlayerId) -> u32 {
        self.battlefield_departure_snapshots(None)
            .filter(|snapshot| {
                snapshot.controller == player && snapshot.card_types.contains(&CardType::Creature)
            })
            .count() as u32
    }

    pub fn spell_cast_event_provenance(&self, spell: ObjectId) -> Option<ProvNodeId> {
        self.projected_records().find_map(|record| {
            record
                .event
                .downcast::<SpellCastEvent>()
                .filter(|event| event.spell == spell)
                .map(|_| record.event.provenance())
        })
    }

    pub fn spell_cast_order(&self, spell: ObjectId) -> Option<u32> {
        let mut order = 0u32;
        for cast in self
            .event_records
            .cast_spells()
            .iter()
            .chain(self.staged_event_records.cast_spells().iter())
        {
            order = order.saturating_add(1);
            if *cast == spell {
                return Some(order);
            }
        }
        None
    }

    /// Spells cast this turn by any of `players` strictly before `spell` was
    /// cast (CR 702.40a storm count). `None` when `spell` wasn't cast this turn.
    pub fn spells_cast_before_spell_for_players(
        &self,
        spell: ObjectId,
        players: &[PlayerId],
    ) -> Option<u32> {
        let mut count = 0u32;
        for record in self.projected_records() {
            let Some(event) = record.event.downcast::<SpellCastEvent>() else {
                continue;
            };
            if event.spell == spell {
                return Some(count);
            }
            if players.contains(&event.caster) {
                count = count.saturating_add(1);
            }
        }
        None
    }

    /// The player who cast `spell` this turn, if it was cast this turn.
    pub fn spell_caster_this_turn(&self, spell: ObjectId) -> Option<PlayerId> {
        self.spell_cast_event_this_turn(spell).map(|event| event.caster)
    }

    pub(crate) fn spell_cast_event_this_turn(&self, spell: ObjectId) -> Option<&SpellCastEvent> {
        // Most queries concern a proposed spell, a permanent, or a copy.
        // The cast-order index includes staged as well as published events.
        self.spell_cast_order(spell)?;
        self.projected_records().find_map(|record| {
            record.event.downcast::<SpellCastEvent>().filter(|event| event.spell == spell)
        })
    }

    pub fn spell_cast_order_for_player(&self, spell: ObjectId, player: PlayerId) -> Option<u32> {
        let mut order = 0u32;
        for record in self.projected_records() {
            let Some(event) = record.event.downcast::<SpellCastEvent>() else {
                continue;
            };
            if event.caster != player {
                continue;
            }
            order = order.saturating_add(1);
            if event.spell == spell {
                return Some(order);
            }
        }
        None
    }

    pub fn spell_cast_snapshot_history(&self) -> Vec<ObjectSnapshot> {
        let mut order = 0u32;
        let mut snapshots = Vec::new();
        for record in self.projected_records() {
            if record.event.downcast::<SpellCastEvent>().is_none() {
                continue;
            }
            order = order.saturating_add(1);
            if let Some(snapshot) = record.object_snapshot.as_ref() {
                let mut snapshot = snapshot.clone();
                snapshot.cast_order_this_turn = Some(order);
                snapshots.push(snapshot);
            }
        }
        snapshots
    }

    /// Exact completed cast receipts for a characteristic-sensitive history
    /// query. An event's caster is independent of its spell's controller.
    /// Absent history is a known empty set; a relevant cast without the
    /// required stack snapshot is incomplete evidence, never a zero count.
    pub fn checked_spell_cast_history(
        &self,
        players: &[PlayerId],
        exclude: Option<ObjectId>,
    ) -> Result<Vec<(PlayerId, ObjectSnapshot)>, crate::effects::ExecutionError> {
        let mut order = 0u32;
        let mut casts = Vec::new();
        for record in self.projected_records() {
            let Some(event) = record.event.downcast::<SpellCastEvent>() else {
                continue;
            };
            order = order.saturating_add(1);
            if !players.contains(&event.caster) || exclude == Some(event.spell) {
                continue;
            }
            let snapshot = event
                .snapshot
                .as_ref()
                .or(record.object_snapshot.as_ref())
                .ok_or_else(|| {
                    crate::effects::ExecutionError::IncompleteEvidence(format!(
                        "cast {:?} has no retained stack snapshot",
                        event.spell
                    ))
                })?;
            if snapshot.object_id != event.spell || snapshot.zone != Zone::Stack {
                return Err(crate::effects::ExecutionError::IncompleteEvidence(format!(
                    "cast {:?} has mismatched retained stack evidence",
                    event.spell
                )));
            }
            let mut snapshot = snapshot.clone();
            snapshot.cast_order_this_turn = Some(order);
            casts.push((event.caster, snapshot));
        }
        Ok(casts)
    }

    pub fn damage_dealt_by_spell_this_turn(
        &self,
        provenance_graph: &ProvenanceGraph,
        spell: ObjectId,
    ) -> u32 {
        let cast_event_provenance = self.spell_cast_event_provenance(spell).filter(|prov| {
            *prov != ProvNodeId::default() && provenance_graph.node(*prov).is_some()
        });

        self.projected_records()
            .filter_map(|record| {
                let damage = record.event.downcast::<DamageEvent>()?;
                if damage.source != spell {
                    return None;
                }

                if let Some(cast_provenance) = cast_event_provenance
                    && !provenance_graph
                        .is_descendant_of(record.event.provenance(), cast_provenance)
                {
                    return None;
                }

                Some(damage.amount)
            })
            .fold(0u32, u32::saturating_add)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum HistoricalObjectIdentity {
    Stable(StableId),
    Object(ObjectId),
}

fn historical_identity(
    object: ObjectId,
    snapshot: Option<&ObjectSnapshot>,
) -> HistoricalObjectIdentity {
    snapshot
        .map(|snapshot| HistoricalObjectIdentity::Stable(snapshot.stable_id))
        .unwrap_or(HistoricalObjectIdentity::Object(object))
}

fn snapshot_is_card(snapshot: &ObjectSnapshot) -> bool {
    !snapshot.is_token && snapshot.kind == crate::object::ObjectKind::Card
}

// "Cards put into a graveyard from anywhere" uses the characteristics
// frozen on arrival, even if a card has since moved again. Keep origin
// LKI for deaths and for older records without arrival snapshots.
fn movement_snapshots(event: &ZoneChangeEvent, cards_from_anywhere: bool) -> &[ObjectSnapshot] {
    if cards_from_anywhere && event.to == Zone::Graveyard && !event.destination_snapshots.is_empty() {
        &event.destination_snapshots
    } else {
        event.snapshots()
    }
}

fn snapshot_is_permanent_card(snapshot: &ObjectSnapshot) -> bool {
    const PERMANENT_CARD_TYPES: [CardType; 6] = [
        CardType::Artifact,
        CardType::Battle,
        CardType::Creature,
        CardType::Enchantment,
        CardType::Land,
        CardType::Planeswalker,
    ];

    snapshot_is_card(snapshot)
        && snapshot
            .card_types
            .iter()
            .any(|card_type| PERMANENT_CARD_TYPES.contains(card_type))
}

/// One entry can publish a zone notification and an ETB notification. Prefer
/// the latter's completed characteristics and count its exact destination
/// incarnation once. A later leave/reenter has a new ID and counts again.
pub(crate) fn completed_entry_snapshots(history: &TurnHistory) -> Vec<&ObjectSnapshot> {
    let mut entries: HashMap<ObjectId, (bool, &ObjectSnapshot)> = HashMap::new();
    for record in history.projected_records() {
        if let Some(event) = record.event.downcast::<EnterBattlefieldEvent>() {
            if let Some(snapshot) = event
                .completed_snapshot
                .as_ref()
                .or(record.object_snapshot.as_ref())
                .filter(|snapshot| {
                    snapshot.zone == Zone::Battlefield && snapshot.object_id == event.object
                })
            {
                match entries.entry(event.object) {
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert((true, snapshot));
                    }
                    std::collections::hash_map::Entry::Occupied(mut entry) if !entry.get().0 => {
                        entry.insert((true, snapshot));
                    }
                    _ => {}
                }
            }
        } else if let Some(event) = record
            .event
            .downcast::<ZoneChangeEvent>()
            .filter(|event| event.is_etb())
        {
            let destinations = if event.result_objects.is_empty() {
                &event.objects
            } else {
                &event.result_objects
            };
            if let Some(snapshot) = record.object_snapshot.as_ref().filter(|snapshot| {
                snapshot.zone == Zone::Battlefield && destinations.contains(&snapshot.object_id)
            }) {
                entries
                    .entry(snapshot.object_id)
                    .or_insert((false, snapshot));
            }
        }
    }
    entries
        .into_values()
        .map(|(_, snapshot)| snapshot)
        .collect()
}

fn historical_cause_matches(
    requested: &crate::events::cause::CauseFilter,
    actual: &crate::events::cause::EventCause,
    source_snapshot: Option<&ObjectSnapshot>,
    game: &GameState,
    ctx: &crate::target::FilterContext,
) -> bool {
    use crate::events::cause::CauseFilterRuntimeExt;
    let Some(you) = ctx.you else {
        return false;
    };
    // Never reopen a later live incarnation to satisfy a historical cause.
    if let Some(filter) = &requested.source_filter
        && !source_snapshot.is_some_and(|snapshot| filter.matches_snapshot(snapshot, ctx, game))
    {
        return false;
    }
    let mut without_source = requested.clone();
    without_source.source_filter = None;
    without_source.matches_with_context_controller(actual, game, you, you)
}

/// Resolve a typed turn-history count against event snapshots.  This is shared
/// by ordinary effect values and continuous/static values so both paths use the
/// same retained-event semantics.
/// The stack object that resolved into `source` this turn: the completed
/// Stack-to-Battlefield move whose destination is `source` (CR 608.3).
pub(crate) fn spell_resolved_into(game: &GameState, source: ObjectId) -> Option<ObjectId> {
    game.turn_store.turn_history.projected_records()
        .filter_map(|record| record.event.downcast::<ZoneChangeEvent>())
        .find(|event| event.from == Zone::Stack
            && event.to == Zone::Battlefield
            && event.destination_objects() == [source])
        .and_then(|event| {
            let origins = event.original_objects();
            (origins.len() == 1).then(|| origins[0])
        })
}

/// The cast event of the spell that resolved into `source` this turn
/// ("When this creature enters, if it was the second spell you cast this
/// turn", Codespell Cleric).
pub(crate) fn resolved_source_cast_event(game: &GameState, source: ObjectId) -> Option<&SpellCastEvent> {
    let spell = spell_resolved_into(game, source)?;
    game.turn_store.turn_history.projected_records()
        .filter_map(|record| record.event.downcast::<SpellCastEvent>())
        .find(|cast| cast.spell == spell)
}

pub(crate) fn resolve_turn_history_count(
    game: &GameState,
    query: &TurnHistoryCount,
    filter_ctx: &crate::target::FilterContext,
    triggering_event: Option<&TriggerEvent>,
) -> i32 {
    let history = &game.turn_store.turn_history;

    match query {
        TurnHistoryCount::LibrarySearches {
            player,
            own_library_only,
        } => history
            .projected_records()
            .filter_map(|record| record.event.downcast::<SearchLibraryEvent>())
            .filter(|event| {
                player.matches_player(event.player, filter_ctx)
                    && (!*own_library_only || event.library_owner == Some(event.player))
            })
            .count() as i32,
        TurnHistoryCount::MaxEnteredBattlefieldByController { player, filter } => {
            let mut historical_filter = filter.clone();
            historical_filter.zone = None;
            let mut counts: HashMap<PlayerId, i32> = HashMap::new();
            for snapshot in completed_entry_snapshots(history) {
                if player.matches_player(snapshot.controller, filter_ctx)
                    && historical_filter.matches_snapshot(snapshot, filter_ctx, game)
                {
                    let count = counts.entry(snapshot.controller).or_default();
                    *count = count.saturating_add(1);
                }
            }
            counts.into_values().max().unwrap_or(0)
        }
        TurnHistoryCount::DestroyedBy { filter, cause } => history
            .projected_records()
            .filter(|record| {
                let Some(event) = record.event.downcast::<crate::events::DestroyEvent>() else {
                    return false;
                };
                event.final_zone.is_some()
                    && event
                        .snapshot
                        .as_ref()
                        .is_some_and(|snapshot| filter.matches_snapshot(snapshot, filter_ctx, game))
                    && event.cause.as_ref().is_some_and(|actual| {
                        historical_cause_matches(
                            cause,
                            actual,
                            record.source_snapshot.as_ref(),
                            game,
                            filter_ctx,
                        )
                    })
            })
            .count() as i32,
        TurnHistoryCount::CastSpellsCounteredBy {
            caster,
            filter,
            cause,
        } => {
            let mut casts = HashSet::new();
            let mut countered = HashSet::new();
            for record in history.projected_records() {
                if let Some(event) = record.event.downcast::<SpellCastEvent>() {
                    if caster.matches_player(event.caster, filter_ctx) {
                        casts.insert(event.spell);
                    }
                    continue;
                }
                let Some(event) = record
                    .event
                    .downcast::<crate::events::SpellCounteredEvent>()
                else {
                    continue;
                };
                if casts.contains(&event.spell)
                    && event
                        .snapshot
                        .as_ref()
                        .or(record.object_snapshot.as_ref())
                        .is_some_and(|snapshot| filter.matches_snapshot(snapshot, filter_ctx, game))
                    && event.cause.as_ref().is_some_and(|actual| {
                        historical_cause_matches(
                            cause,
                            actual,
                            record.source_snapshot.as_ref(),
                            game,
                            filter_ctx,
                        )
                    })
                {
                    countered.insert(event.spell);
                }
            }
            countered.len() as i32
        }

        TurnHistoryCount::Died { filter, .. } => {
            let mut historical_filter = filter.clone();
            historical_filter.zone = None;
            // CR 400.7: "another <creature> died" excludes only the source's
            // own incarnation. A source that died and returned is a new
            // object, so its earlier death is another creature's death
            // (White Glove Gourmand); the live stable-id match must not hide it.
            let exclude_source = std::mem::take(&mut historical_filter.other);
            history
                .projected_records()
                .filter_map(|record| record.event.downcast::<ZoneChangeEvent>())
                .filter(|event| event.is_dies())
                .flat_map(ZoneChangeEvent::snapshots)
                .filter(|snapshot| !exclude_source || filter_ctx.source != Some(snapshot.object_id))
                .filter(|snapshot| historical_filter.matches_snapshot(snapshot, filter_ctx, game))
                .count() as i32
        }
        TurnHistoryCount::DiedTotalPower(filter) => {
            let mut historical_filter = filter.clone();
            historical_filter.zone = None;
            history
                .projected_records()
                .filter_map(|record| record.event.downcast::<ZoneChangeEvent>())
                .filter(|event| event.is_dies())
                .flat_map(ZoneChangeEvent::snapshots)
                .filter(|snapshot| historical_filter.matches_snapshot(snapshot, filter_ctx, game))
                .map(|snapshot| snapshot.power.unwrap_or(0))
                .fold(0i32, i32::saturating_add)
        }
        TurnHistoryCount::EnteredBattlefield(filter) => {
            let mut historical_filter = filter.clone();
            historical_filter.zone = None;
            completed_entry_snapshots(history)
                .into_iter()
                .filter(|snapshot| historical_filter.matches_snapshot(snapshot, filter_ctx, game))
                .count() as i32
        }
        TurnHistoryCount::TurnedFaceUp(player_filter) => history
            .projected_records()
            .filter_map(|record| record.event.downcast::<crate::events::TurnedFaceUpEvent>())
            .filter(|event| player_filter.matches_player(event.player, filter_ctx))
            .count() as i32,
        TurnHistoryCount::TokensCreated(player_filter) => history
            .projected_records()
            .filter_map(|record| record.event.downcast::<CreateTokensEvent>())
            .filter(|event| player_filter.matches_player(event.controller, filter_ctx))
            .map(|event| {
                u32::try_from(event.total_count()).unwrap_or(u32::MAX)
            })
            .fold(0i32, |total, amount| total.saturating_add(ironsmith_core::quantity::clamp_i32_from_u32(amount))),
        TurnHistoryCount::TokensCreatedMatching {
            player: player_filter,
            filter,
        } => {
            let mut historical_filter = filter.clone();
            historical_filter.zone = None;
            history
                .projected_records()
                .filter_map(|record| record.event.downcast::<CreateTokensEvent>())
                .filter(|event| player_filter.matches_player(event.controller, filter_ctx))
                .map(|event| {
                    let count = event.matching_count(|key| {
                        event.group_object(key).is_some_and(|token| {
                            historical_filter.matches(&token, filter_ctx, game)
                        })
                    });
                    u32::try_from(count).unwrap_or(u32::MAX)
                })
                .fold(0i32, |total, amount| total.saturating_add(ironsmith_core::quantity::clamp_i32_from_u32(amount)))
        }
        TurnHistoryCount::PutIntoGraveyard { owner, from } => history
            .projected_records()
            .filter_map(|record| record.event.downcast::<ZoneChangeEvent>())
            .filter(|event| event.to == Zone::Graveyard)
            .filter(|event| from.is_empty() || from.contains(&event.from))
            .flat_map(ZoneChangeEvent::snapshots)
            .filter(|snapshot| snapshot_is_card(snapshot) && owner.matches_player(snapshot.owner, filter_ctx))
            .count() as i32,
        TurnHistoryCount::MovedZonesEver { filter, from, to } => {
            let mut historical_filter = filter.clone();
            historical_filter.zone = None;
            let cards_from_anywhere = from.is_none() && filter.has_explicit_card_noun();
            let mut seen = std::collections::HashSet::new();
            game.retained_action_observations()
                .filter_map(|record| record.downcast::<ZoneChangeEvent>())
                .filter(|event| from.is_none_or(|zone|zone==event.from) && to.is_none_or(|zone|zone==event.to))
                .flat_map(|event| movement_snapshots(event, cards_from_anywhere))
                .filter(|snapshot| !filter.has_explicit_card_noun() || snapshot_is_card(snapshot))
                .filter(|snapshot|seen.insert(snapshot.object_id))
                .filter(|snapshot|historical_filter.matches_snapshot(snapshot,filter_ctx,game))
                .count().min(i32::MAX as usize) as i32
        }
        TurnHistoryCount::MovedZones { filter, from, to } => {
            let mut historical_filter = filter.clone();
            historical_filter.zone = None;
            let cards_from_anywhere = from.is_none() && filter.has_explicit_card_noun();
            history
                .projected_records()
                .filter_map(|record| {
                    let event = record.event.downcast::<ZoneChangeEvent>()?;
                    if from.is_some_and(|zone| zone != event.from)
                        || to.is_some_and(|zone| zone != event.to)
                    {
                        return None;
                    }
                    let snapshots = movement_snapshots(event, cards_from_anywhere);
                    if !snapshots.is_empty() {
                        Some(snapshots.to_vec())
                    } else {
                        record
                            .object_snapshot
                            .clone()
                            .map(|snapshot| vec![snapshot])
                    }
                })
                .flatten()
                // "Creature cards" excludes both tokens and spell copies.
                // "Creatures" still counts tokens dying. Check the retained
                // object kind even after state-based actions removed it.
                .filter(|snapshot| !filter.has_explicit_card_noun() || snapshot_is_card(snapshot))
                .filter(|snapshot| historical_filter.matches_snapshot(snapshot, filter_ctx, game))
                .count() as i32
        }
        TurnHistoryCount::Sacrificed { player, filter } => history
            .projected_records()
            .filter_map(|record| {
                let event = record.event.downcast::<SacrificeEvent>()?;
                let snapshot = event
                    .snapshot
                    .as_ref()
                    .or(record.object_snapshot.as_ref())?;
                let sacrificing_player = event.sacrificing_player.unwrap_or(snapshot.controller);
                Some((sacrificing_player, snapshot))
            })
            .filter(|(sacrificing_player, snapshot)| {
                player.matches_player(*sacrificing_player, filter_ctx)
                    && filter.matches_snapshot(snapshot, filter_ctx, game)
            })
            .count() as i32,
        TurnHistoryCount::SacrificedDistinct {
            characteristic,
            player,
            filter,
        } => {
            // Each value counts once however many sacrificed permanents had
            // it; each permanent is read as it last existed on the battlefield.
            let mut seen = std::collections::HashSet::new();
            for record in history.projected_records() {
                let Some(event) = record.event.downcast::<SacrificeEvent>() else {
                    continue;
                };
                let Some(snapshot) = event.snapshot.as_ref().or(record.object_snapshot.as_ref())
                else {
                    continue;
                };
                let sacrificing_player = event.sacrificing_player.unwrap_or(snapshot.controller);
                if !player.matches_player(sacrificing_player, filter_ctx)
                    || !filter.matches_snapshot(snapshot, filter_ctx, game)
                {
                    continue;
                }
                seen.extend(snapshot.distinct_characteristic_keys(*characteristic));
            }
            seen.len() as i32
        }
        TurnHistoryCount::SacrificedCardTypes { player, filter } => {
            // A card type counts once however many sacrificed permanents had
            // it; each permanent is read as it last existed on the battlefield.
            let mut card_types = Vec::<CardType>::new();
            for record in history.projected_records() {
                let Some(event) = record.event.downcast::<SacrificeEvent>() else {
                    continue;
                };
                let Some(snapshot) = event.snapshot.as_ref().or(record.object_snapshot.as_ref())
                else {
                    continue;
                };
                let sacrificing_player = event.sacrificing_player.unwrap_or(snapshot.controller);
                if !player.matches_player(sacrificing_player, filter_ctx)
                    || !filter.matches_snapshot(snapshot, filter_ctx, game)
                {
                    continue;
                }
                for card_type in &snapshot.card_types {
                    if !card_types.contains(card_type) {
                        card_types.push(*card_type);
                    }
                }
            }
            card_types.len() as i32
        }
        TurnHistoryCount::CountersPutOn {
            source_controller,
            counter_type,
            filter,
        } => history
            .projected_records()
            .filter_map(|record| {
                let snapshot = record.object_snapshot.as_ref()?;
                if let Some(player) = source_controller {
                    let event = record
                        .event
                        .downcast::<crate::events::MarkersChangedEvent>()?;
                    return (event.is_added()
                        && event.object().is_some()
                        && event.marker.as_counter().is_some()
                        && counter_type
                            .is_none_or(|kind| event.marker.as_counter() == Some(kind))
                        && event
                            .source_controller
                            .is_some_and(|actor| player.matches_player(actor, filter_ctx))
                        && filter.matches_snapshot(snapshot, filter_ctx, game))
                    .then_some(event.amount);
                }
                // CR 122.6: counters an object is given as it enters (and
                // counters put by effects, reported as added markers) are
                // "put on" it just like a bare counter placement.
                let (placed_type, amount) =
                    if let Some(event) = record.event.downcast::<CounterPlacedEvent>() {
                        (event.counter_type, event.amount)
                    } else {
                        let event = record
                            .event
                            .downcast::<crate::events::MarkersChangedEvent>()?;
                        if !event.is_added() || event.object().is_none() {
                            return None;
                        }
                        (event.marker.as_counter()?, event.amount)
                    };
                (counter_type.is_none_or(|counter_type| placed_type == counter_type)
                    && filter.matches_snapshot(snapshot, filter_ctx, game))
                .then_some(amount)
            })
            .fold(0i32, |total, amount| total.saturating_add(ironsmith_core::quantity::clamp_i32_from_u32(amount))),
        TurnHistoryCount::CombatDamageSourcesToPlayers { player, recipients, filter } => {
            let mut seen = HashSet::new();
            for record in history.projected_records() {
                let Some(event) = record.event.downcast::<DamageEvent>() else {
                    continue;
                };
                if !event.is_combat || event.amount == 0 {
                    continue;
                }
                let DamageTarget::Player(target) = event.target else {
                    continue;
                };
                // The source as it existed when it dealt the damage (LKI), so
                // a creature that died afterwards still counts.
                let Some(source) = record
                    .source_snapshot
                    .as_ref()
                    .filter(|snapshot| snapshot.object_id == event.source)
                    .or_else(|| {
                        record
                            .object_snapshot
                            .as_ref()
                            .filter(|snapshot| snapshot.object_id == event.source)
                    })
                else {
                    continue;
                };
                if !recipients.matches_player(target, filter_ctx)
                    || !player.matches_player(source.controller, filter_ctx)
                    || !filter.matches_snapshot(source, filter_ctx, game)
                {
                    continue;
                }
                // One incarnation counts once however many players it hit.
                seen.insert(event.source);
            }
            seen.len() as i32
        }
        TurnHistoryCount::CreaturesAttackedWith {
            player,
            filter,
            this_combat,
            attacked,
        } => {
            let mut seen = HashSet::new();
            let current_combat = game.turn_store.combat_phases_started_this_turn;
            for record in history.projected_records().rev() {
                // "attacked this combat": only the current combat phase's
                // declarations (CR 506.1, CR 508.1).
                if *this_combat
                    && record
                        .event
                        .downcast::<crate::events::BeginningOfCombatEvent>()
                        .is_some()
                {
                    break;
                }
                let Some(event) = record.event.downcast::<CreatureAttackedEvent>() else {
                    continue;
                };
                if *this_combat
                    && event
                        .combat_phase
                        .is_some_and(|combat_phase| combat_phase != current_combat)
                {
                    continue;
                }
                if let Some(attacked) = attacked {
                    let crate::triggers::event::AttackEventTarget::Player(defender) = event.target
                    else {
                        continue;
                    };
                    if !attacked.matches_player(defender, filter_ctx) {
                        continue;
                    }
                }
                let Some(snapshot) = record.object_snapshot.as_ref() else {
                    continue;
                };
                if !player.matches_player(snapshot.controller, filter_ctx)
                    || !filter.matches_snapshot(snapshot, filter_ctx, game)
                {
                    continue;
                }
                // Repeated attacks by one incarnation count once. A blink
                // creates a new object even though its physical stable ID survives.
                seen.insert(event.attacker);
            }
            seen.len() as i32
        }
        TurnHistoryCount::PlayersAttackedThisCombat(player) => {
            let mut seen = HashSet::new();
            // The declaration cache also covers callers which record combat
            // declarations directly. Projected records cover prepared histories.
            for ((combat, attacker), defenders) in &history.players_attacked_in_combat {
                if *combat == game.turn_store.combat_phases_started_this_turn
                    && player.matches_player(*attacker, filter_ctx) {
                    seen.extend(defenders.iter().copied().filter(|defender| defender != attacker));
                }
            }
            for record in history.projected_records().rev() {
                if record
                    .event
                    .downcast::<crate::events::BeginningOfCombatEvent>()
                    .is_some()
                {
                    break;
                }
                let Some(event) = record.event.downcast::<CreatureAttackedEvent>() else {
                    continue;
                };
                let Some(snapshot) = record.object_snapshot.as_ref() else {
                    continue;
                };
                if player.matches_player(snapshot.controller, filter_ctx)
                    && let crate::triggers::event::AttackEventTarget::Player(defender) =
                        event.target
                {
                    if defender != snapshot.controller { seen.insert(defender); }
                }
            }
            seen.len() as i32
        }
        TurnHistoryCount::OpponentsAttacked(player) => {
            let mut seen = HashSet::new();
            for record in history.projected_records() {
                let Some(event) = record.event.downcast::<CreatureAttackedEvent>() else {
                    continue;
                };
                let Some(snapshot) = record.object_snapshot.as_ref() else {
                    continue;
                };
                if !player.matches_player(snapshot.controller, filter_ctx) {
                    continue;
                }
                if let crate::triggers::event::AttackEventTarget::Player(defender) = event.target
                    // A departed defender still counts. Use the attacker's team
                    // relationship, not the querying player's live opponents.
                    && game.are_opponents(snapshot.controller, defender)
                {
                    seen.insert(defender);
                }
            }
            seen.len() as i32
        }
        TurnHistoryCount::PlayersDiscarded(player) => history
            .projected_records()
            .filter_map(|record| record.event.downcast::<CardDiscardedEvent>())
            .map(|event| event.player)
            .filter(|discarding_player| player.matches_player(*discarding_player, filter_ctx))
            .collect::<HashSet<_>>()
            .len() as i32,
        TurnHistoryCount::PlayersDealtDamage(player) => history
            .projected_records()
            .filter_map(|record| record.event.downcast::<DamageEvent>())
            .filter(|event| event.amount > 0)
            .filter_map(|event| match event.target {
                DamageTarget::Player(target) if player.matches_player(target, filter_ctx) => {
                    Some(target)
                }
                _ => None,
            })
            .collect::<HashSet<_>>()
            .len() as i32,
        TurnHistoryCount::PlayersDealtCombatDamageBy { players, sources } => history
            .projected_records()
            .filter_map(|record| {
                let event = record.event.downcast::<DamageEvent>()?;
                if !event.is_combat || event.amount == 0 {
                    return None;
                }
                let DamageTarget::Player(target) = event.target else {
                    return None;
                };
                let source = record
                    .source_snapshot
                    .as_ref()
                    .or(record.object_snapshot.as_ref())?;
                // A player's later departure doesn't undo earlier combat damage.
                let matches_recipient = match (players, filter_ctx.you) {
                    (crate::PlayerFilter::Opponent, Some(controller)) => game
                        .historical_opponents(controller, filter_ctx.source)
                        .any(|opponent| opponent == target),
                    _ => players.matches_player(target, filter_ctx),
                };
                (matches_recipient && sources.matches_snapshot(source, filter_ctx, game))
                .then_some(target)
            })
            .collect::<HashSet<_>>()
            .len()
            as i32,
        TurnHistoryCount::DiscardedOrCycled(player) => {
            let mut seen = HashSet::new();
            for record in history.projected_records() {
                if let Some(event) = record.event.downcast::<CardDiscardedEvent>()
                    && player.matches_player(event.player, filter_ctx)
                {
                    seen.insert(historical_identity(event.card, event.snapshot.as_ref()));
                }
                if let Some(event) = record.event.downcast::<KeywordActionEvent>()
                    && event.action == KeywordActionKind::Cycle
                    && player.matches_player(event.player, filter_ctx)
                {
                    seen.insert(historical_identity(event.source, event.snapshot.as_ref()));
                }
            }
            seen.len() as i32
        }
        TurnHistoryCount::CardsDrawn(player) => history
            .projected_records()
            .filter_map(|record| record.event.downcast::<CardsDrawnEvent>())
            .filter(|event| player.matches_player(event.player, filter_ctx))
            .map(CardsDrawnEvent::amount)
            .fold(0i32, |total, amount| total.saturating_add(ironsmith_core::quantity::clamp_i32_from_u32(amount))),
        TurnHistoryCount::KeywordActionsPerformed { player, actions } => history
            .projected_records()
            .filter_map(|record| record.event.downcast::<KeywordActionEvent>())
            .filter(|event| {
                actions.contains(&event.action) && player.matches_player(event.player, filter_ctx)
            })
            .count()
            as i32,
        TurnHistoryCount::CountersRemovedFrom {
            counter_type,
            filter,
        } => {
            let mut historical_filter = filter.clone();
            historical_filter.zone = None;
            history
                .projected_records()
                .filter_map(|record| {
                    let event = record
                        .event
                        .downcast::<crate::events::MarkersChangedEvent>()?;
                    let counter = event.marker.as_counter()?;
                    if !event.is_removed()
                        || event.object().is_none()
                        || counter_type.is_some_and(|kind| kind != counter)
                    {
                        return None;
                    }
                    let snapshot = record.object_snapshot.as_ref()?;
                    historical_filter
                        .matches_snapshot(snapshot, filter_ctx, game)
                        .then_some(event.amount)
                })
                .fold(0i32, |total, amount| total.saturating_add(ironsmith_core::quantity::clamp_i32_from_u32(amount)))
        }
        TurnHistoryCount::Cycled(player) => {
            let mut seen = HashSet::new();
            for record in history.projected_records() {
                let Some(event) = record.event.downcast::<KeywordActionEvent>() else {
                    continue;
                };
                if event.action != KeywordActionKind::Cycle
                    || !player.matches_player(event.player, filter_ctx)
                {
                    continue;
                }
                seen.insert(historical_identity(event.source, event.snapshot.as_ref()));
            }
            seen.len() as i32
        }
        TurnHistoryCount::DealtExcessDamage(filter) => history
            .projected_records()
            .filter_map(|record| {
                let event = record.event.downcast::<DamageEvent>()?;
                if event.excess_damage == 0
                    || !matches!(event.target, DamageTarget::Object(_))
                {
                    return None;
                }
                event
                    .target_snapshot
                    .as_ref()
                    .or(record.object_snapshot.as_ref())
            })
            .filter(|snapshot| filter.matches_snapshot(snapshot, filter_ctx, game))
            .count() as i32,
        TurnHistoryCount::PlayerCountersRemoved {
            player,
            counter_type,
        } => history
            .projected_records()
            .filter_map(|record| {
                let event = record
                    .event
                    .downcast::<crate::events::MarkersChangedEvent>()?;
                let counter = event.marker.as_counter()?;
                let owner = event.player()?;
                (event.is_removed()
                    && counter_type.is_none_or(|kind| kind == counter)
                    && player.matches_player(owner, filter_ctx))
                .then_some(event.amount)
            })
            .fold(0i32, |total, amount| total.saturating_add(ironsmith_core::quantity::clamp_i32_from_u32(amount))),
        TurnHistoryCount::LandsPlayed(player) => game
            .players
            .iter()
            .filter(|candidate| player.matches_player(candidate.id, filter_ctx))
            .map(|candidate| ironsmith_core::quantity::clamp_i32_from_u32(candidate.lands_played_this_turn))
            .fold(0i32, i32::saturating_add),
        TurnHistoryCount::PlayersLostLife(player) => history
            .projected_records()
            .filter_map(|record| record.event.downcast::<LifeLossEvent>())
            .filter(|event| event.amount > 0 && match (player, filter_ctx.you) {
                (crate::PlayerFilter::Opponent, Some(controller)) => {
                    game.are_opponents(controller, event.player)
                        && game.player_is_within_source_range(controller, event.player, filter_ctx.source)
                }
                _ => player.matches_player(event.player, filter_ctx),
            })
            .map(|event| event.player)
            .collect::<HashSet<_>>()
            .len() as i32,
        TurnHistoryCount::UntappedLandsAtTurnStart(player) => history
            .untapped_lands_at_turn_start
            .iter()
            .filter(|(player_id, _)| player.matches_player(**player_id, filter_ctx))
            .map(|(_, count)| ironsmith_core::quantity::clamp_i32_from_u32(*count))
            .fold(0i32, i32::saturating_add),
        TurnHistoryCount::Descended(player) => history
            .projected_records()
            .filter_map(|record| record.event.downcast::<ZoneChangeEvent>())
            .filter(|event| event.to == Zone::Graveyard && event.from != Zone::Graveyard)
            .flat_map(|event| {
                if event.destination_snapshots.is_empty() {
                    event.snapshots()
                } else {
                    event.destination_snapshots.as_slice()
                }
            })
            .filter(|snapshot| {
                snapshot_is_permanent_card(snapshot)
                    && player.matches_player(snapshot.owner, filter_ctx)
            })
            .count() as i32,
        TurnHistoryCount::DamageDealtBySource => history
            .projected_records()
            .filter_map(|record| record.event.downcast::<DamageEvent>())
            .filter(|event| Some(event.source) == filter_ctx.source)
            .map(|event| event.amount)
            .fold(0i32, |total, amount| total.saturating_add(ironsmith_core::quantity::clamp_i32_from_u32(amount))),
        TurnHistoryCount::DamageDealtToSource => {
            let source_object = filter_ctx.source.or_else(|| {
                filter_ctx
                    .source_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.object_id)
            });
            history.projected_records()
                .filter_map(|record| record.event.downcast::<DamageEvent>())
                .filter(|event| matches!(event.target,DamageTarget::Object(target) if source_object == Some(target)))
                .map(|event| event.amount)
                .fold(0i32, |total, amount| total.saturating_add(ironsmith_core::quantity::clamp_i32_from_u32(amount)))
        }
        TurnHistoryCount::SpellsCast {
            player,
            filter,
            from_zone,
            from_outside_hand,
            exclude_source,
            before_triggering_spell,
        } => {
            // The spell that resolved into this permanent (a self-reference
            // also identifies it). Use the completed move to distinguish it
            // from earlier incarnations of the same physical card.
            let resolved_source_spell = || {
                filter_ctx.source.and_then(|source| spell_resolved_into(game, source))
            };
            let triggering_cast = if *before_triggering_spell {
                triggering_event
                    .and_then(|event| {
                        event
                            .downcast::<SpellCastEvent>()
                            .map(|cast| (event.provenance(), cast.spell))
                    })
                    // "When this creature enters, if it was the second spell
                    // you cast this turn" (Codespell Cleric): an enters
                    // trigger has no cast event; "it" is the spell that
                    // resolved into the source (CR 603.4, 608.3).
                    .or_else(|| {
                        resolved_source_spell().map(|spell| (ProvNodeId::default(), spell))
                    })
            } else {
                None
            };
            if *before_triggering_spell && triggering_cast.is_none() {
                return 0;
            }

            let mut count = 0i32;
            let mut found_boundary = !*before_triggering_spell;
            // Self-reference also identifies the spell that resolved into
            // this permanent. Use the completed move to distinguish it from
            // earlier incarnations of the same physical card.
            let source_spell = if *exclude_source {
                resolved_source_spell()
            } else {
                None
            };
            for record in history.projected_records() {
                let Some(event) = record.event.downcast::<SpellCastEvent>() else {
                    continue;
                };
                if let Some((trigger_provenance, trigger_spell)) = triggering_cast {
                    let same_provenance = trigger_provenance != ProvNodeId::default()
                        && record.event.provenance() == trigger_provenance;
                    if same_provenance || event.spell == trigger_spell {
                        found_boundary = true;
                        break;
                    }
                }
                let Some(snapshot) = event.snapshot.as_ref().or(record.object_snapshot.as_ref())
                else {
                    continue;
                };
                if player.matches_player(event.caster, filter_ctx)
                    && from_zone.is_none_or(|zone| event.from_zone == zone)
                    && (!*from_outside_hand || event.from_zone != Zone::Hand)
                    && (!*exclude_source || (Some(snapshot.object_id) != filter_ctx.source
                        && Some(snapshot.object_id) != source_spell))
                    && filter.matches_snapshot(snapshot, filter_ctx, game)
                {
                    count = count.saturating_add(1);
                }
            }
            if found_boundary { count } else { 0 }
        }
        TurnHistoryCount::ColorsAmongPermanentsAndSpellsCast(player) => {
            let mut colors = ColorSet::new();
            for &object_id in &game.battlefield {
                let Some(object) = game.object(object_id) else {
                    continue;
                };
                if player.matches_player(game.controller_of(object), filter_ctx)
                    && let Some(current) = game.current_colors(object_id)
                {
                    colors = colors.union(current);
                }
            }
            for record in history.projected_records() {
                let Some(event) = record.event.downcast::<SpellCastEvent>() else {
                    continue;
                };
                if !player.matches_player(event.caster, filter_ctx) {
                    continue;
                }
                if let Some(snapshot) = event.snapshot.as_ref().or(record.object_snapshot.as_ref())
                {
                    colors = colors.union(snapshot.colors);
                }
            }
            colors.count() as i32
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::builders::CardDefinitionBuilder;
    use crate::events::EventCause;
    use crate::filter::{ObjectFilter, PlayerFilter, StackObjectKind};
    use crate::ids::CardId;

    fn cast_event(game: &GameState, spell: ObjectId, caster: PlayerId) -> TriggerEvent {
        let snapshot = ObjectSnapshot::from_object(
            game.object(spell).expect("spell object should exist"),
            game,
        );
        TriggerEvent::new_with_provenance(
            SpellCastEvent::new_with_snapshot(spell, caster, Zone::Hand, snapshot),
            ProvNodeId::default(),
        )
    }

    #[test]
    fn inline_occurrence_promotes_without_affecting_an_earlier_branch() {
        let mut index = SlotIndex::default();
        index_slot(&mut index, 1, 2);
        let mut fork = index.clone();
        index_slot(&mut fork, 1, 0);
        index_slot(&mut fork, 3, 1);
        assert_eq!(fork.get(&1).unwrap(), &[0, 2]);
        assert_eq!(fork.get(&3).unwrap(), &[1]);
        unindex_slot(&mut fork, 1, 0);
        assert_eq!(fork.get(&1).unwrap(), &[2]);
        assert!(index.get(&3).is_none());
        unindex_slot(&mut index, 1, 2);
        assert!(index.get(&1).is_none());
    }

    #[test]
    fn short_history_promotes_with_all_aliases_and_keeps_its_checkpoint() {
        let mut index = OccurrenceIndex::default();
        for slot in 0..6 {
            index_slot(&mut index, slot, slot);
        }
        index_slot(&mut index, 2, 7);
        let checkpoint = index.clone();
        unindex_slot(&mut index, 4, 4);
        for slot in 8..40 {
            index_slot(&mut index, slot, slot);
        }
        assert!(index.get(&4).is_none());
        assert_eq!(index.get(&2).unwrap(), &[2, 7]);
        unindex_slot(&mut index, 2, 2);
        assert_eq!(index.get(&2).unwrap(), &[7]);
        assert_eq!(checkpoint.get(&4).unwrap(), &[4]);
        assert_eq!(checkpoint.get(&2).unwrap(), &[2, 7]);
        assert!(checkpoint.get(&8).is_none());
    }

    #[test]
    fn record_index_keeps_aliases_sorted_when_a_branch_removes_slots() {
        let mut index = OccurrenceIndex::default();
        for slot in [7, 1, 4] {
            index_slot(&mut index, 23, slot);
        }
        let original = index.clone();
        unindex_slot(&mut index, 23, 1);
        unindex_slot(&mut index, 23, 7);
        assert_eq!(index.get(&23).unwrap(), &[4]);
        unindex_slot(&mut index, 23, 7);
        assert_eq!(index.get(&23).unwrap(), &[4]);
        unindex_slot(&mut index, 23, 4);
        assert!(index.is_empty());
        assert_eq!(original.get(&23).unwrap(), &[1, 4, 7]);
    }

    #[test]
    fn capture_shares_only_identical_receipts_and_preserves_checkpoint() {
        let mut game = GameState::new(vec!["Alice".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = CardDefinitionBuilder::new(CardId::new(), "Spell")
            .card_types(vec![CardType::Sorcery])
            .build();
        let spell = game.create_object_from_definition(&card, alice, Zone::Stack);
        let mut event = cast_event(&game, spell, alice);
        let mut history = TurnHistory::default();
        history.record_event(&event, None, None);
        let mut archive = history.event_records.clone();
        let original = archive.clone();

        event.mark_ordinary_triggers_captured();
        assert!(history.retain_trigger_capture_receipt(&event, &mut archive));
        let current = history.event_records.slot(0).clone();
        assert!(Arc::ptr_eq(&current, archive.slot(0)));
        assert!(current.event.ordinary_triggers_captured());
        assert!(!original[0].event.ordinary_triggers_captured());
        assert!(history.retain_trigger_capture_receipt(&event, &mut archive));
        assert!(Arc::ptr_eq(&current, archive.slot(0)));
        assert!(Arc::ptr_eq(&current, history.event_records.slot(0)));

        // Same occurrence, different accumulated proof in the archive.
        let mut archive = original.clone();
        let mut delayed = original[0].event.clone();
        delayed.mark_delayed_triggers_captured();
        assert!(history.retain_trigger_capture_receipt(&delayed, &mut archive));
        assert!(history.event_records[0].event.triggers_captured());
        assert!(!archive[0].event.ordinary_triggers_captured());
        assert!(archive[0].event.delayed_triggers_captured());
        assert!(!original[0].event.delayed_triggers_captured());
        assert_eq!(archive.cast_spells().len(), 1);
        assert_eq!(archive.cast_spells()[0], spell);
    }

    #[test]
    fn cast_event_lookup_follows_staging_and_forked_publication() {
        let mut game = GameState::new(vec!["Alice".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = CardDefinitionBuilder::new(CardId::new(), "Spell")
            .card_types(vec![CardType::Sorcery]).build();
        let spell = game.create_object_from_definition(&card, alice, Zone::Stack);
        let event = cast_event(&game, spell, alice);
        let mut history = TurnHistory::default();
        assert!(history.spell_cast_event_this_turn(spell).is_none());
        history.stage_event(&event, None, None);
        let mut fork = history.clone();
        assert_eq!(history.spell_caster_this_turn(spell), Some(alice));
        fork.record_event(&event, None, None);
        assert_eq!(fork.spell_caster_this_turn(spell), Some(alice));
        history.staged_event_records.clear();
        assert!(history.spell_cast_event_this_turn(spell).is_none());
        assert_eq!(fork.spell_cast_order(spell), Some(1));
    }

    #[test]
    fn persistent_turn_records_preserve_staging_batches_and_branch_isolation() {
        let mut game = GameState::new(vec!["Alice".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = CardDefinitionBuilder::new(CardId::new(), "Recorded object")
            .card_types(vec![CardType::Creature])
            .build();
        let object = game.create_object_from_definition(&card, alice, Zone::Battlefield);
        let snapshot = ObjectSnapshot::from_object(game.object(object).unwrap(), &game);
        let mut provenance = ProvenanceGraph::default();
        let mut history = TurnHistory::default();
        for amount in 1..=130 {
            let event = TriggerEvent::new_with_provenance(
                LifeLossEvent::from_effect(alice, amount),
                provenance.alloc_root_event(EventKind::LifeLoss),
            );
            history.record_event(&event, Some(snapshot.clone()), Some(snapshot.clone()));
        }
        let previous = history.clone();
        let mut branch = history.clone();
        assert!(std::ptr::eq(
            &history.event_records[64],
            &branch.event_records[64]
        ));
        assert!(std::ptr::eq(
            history.event_records[64].object_snapshot.as_ref().unwrap(),
            branch.event_records[64].object_snapshot.as_ref().unwrap()
        ));
        let mark = history.begin_simultaneous_batch();
        assert_eq!(mark, None);
        assert_eq!(history.simultaneous_batch_start, Some(130));
        assert_eq!(branch.simultaneous_batch_start, None);
        assert!(history.event_records.provenances.is_none());
        let mut speculative = history.event_records.clone();
        let removed = speculative[10].event.provenance();
        speculative.remove_provenance(removed);
        assert_eq!(speculative.len(), 129);
        assert!(speculative.iter().all(|record| record.event.provenance() != removed));
        assert!(history.event_records.provenances.is_none());
        assert_eq!(history.event_records[10].event.provenance(), removed);
        let staged_id = provenance.alloc_root_event(EventKind::LifeLoss);
        let staged =
            TriggerEvent::new_with_provenance(LifeLossEvent::from_effect(alice, 2), staged_id);
        history.stage_event(&staged, Some(snapshot.clone()), None);
        let replacement =
            TriggerEvent::new_with_provenance(LifeLossEvent::from_effect(alice, 3), staged_id);
        history.stage_event(&replacement, Some(snapshot.clone()), None);
        assert_eq!(history.staged_event_records.len(), 1);
        assert_eq!(history.projected_records().count(), 131);
        let staged_branch = history.clone();
        history.record_event(&replacement, Some(snapshot.clone()), None);
        assert!(history.staged_event_records.is_empty());
        assert_eq!(staged_branch.staged_event_records.len(), 1);
        assert_eq!(history.event_kind_count(EventKind::LifeLoss), 131);
        assert_eq!(history.total_life_lost_for_players(&[alice]), 8518);
        history.end_simultaneous_batch(mark);
        assert_eq!(history.simultaneous_batch_start, None);
        branch.event_records.truncate(65);
        assert_eq!(branch.event_records.len(), 65);
        assert_eq!(previous.event_records.len(), 130);
        assert_eq!(
            previous
                .event_records
                .iter()
                .rev()
                .next()
                .unwrap()
                .event
                .downcast::<LifeLossEvent>()
                .unwrap()
                .amount,
            130
        );
        history.clear_for_new_turn();
        assert!(history.event_records.is_empty());
        assert_eq!(previous.total_life_lost_for_players(&[alice]), 8515);
        assert_eq!(staged_branch.projected_records().count(), 131);
    }

    #[test]
    fn triggering_cast_boundary_excludes_the_trigger_and_later_responses() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let instant = CardDefinitionBuilder::new(CardId::new(), "History Instant")
            .card_types(vec![CardType::Instant])
            .build();

        let alice_first = game.create_object_from_definition(&instant, alice, Zone::Stack);
        let bob_first = game.create_object_from_definition(&instant, bob, Zone::Stack);
        let triggering_spell = game.create_object_from_definition(&instant, alice, Zone::Stack);
        let response_spell = game.create_object_from_definition(&instant, alice, Zone::Stack);
        for (spell, caster) in [(alice_first, alice), (bob_first, bob)] {
            game.record_turn_history_event(&cast_event(&game, spell, caster));
        }
        let triggering_event = cast_event(&game, triggering_spell, alice);
        game.record_turn_history_event(&triggering_event);
        game.record_turn_history_event(&cast_event(&game, response_spell, alice));

        let mut spell_filter = ObjectFilter::default();
        spell_filter.card_types = vec![CardType::Instant, CardType::Sorcery];
        spell_filter.stack_kind = Some(StackObjectKind::Spell);
        let before_trigger = TurnHistoryCount::SpellsCast {
            player: PlayerFilter::You,
            filter: spell_filter.clone(),
            from_zone: None,
            from_outside_hand: false,
            exclude_source: false,
            before_triggering_spell: true,
        };
        let alice_ctx = crate::filter::FilterContext::new(alice);
        assert_eq!(
            resolve_turn_history_count(&game, &before_trigger, &alice_ctx, Some(&triggering_event),),
            1,
            "Alice's response after the triggering cast is outside the boundary"
        );

        let before_trigger_any = TurnHistoryCount::SpellsCast {
            player: PlayerFilter::Any,
            filter: spell_filter.clone(),
            from_zone: None,
            from_outside_hand: false,
            exclude_source: false,
            before_triggering_spell: true,
        };
        assert_eq!(
            resolve_turn_history_count(
                &game,
                &before_trigger_any,
                &alice_ctx,
                Some(&triggering_event),
            ),
            2,
            "Sentinel-style counts include all players but stop at the triggering cast"
        );

        let ordinary_other = TurnHistoryCount::SpellsCast {
            player: PlayerFilter::You,
            filter: spell_filter,
            from_zone: None,
            from_outside_hand: false,
            exclude_source: true,
            before_triggering_spell: false,
        };
        let source_ctx = crate::filter::FilterContext::new(alice).with_source(triggering_spell);
        assert_eq!(
            resolve_turn_history_count(&game, &ordinary_other, &source_ctx, None),
            2,
            "ordinary other-spell counts include later casts and exclude only the source spell"
        );
    }

    #[test]
    fn descended_history_count_uses_owner_and_permanent_card_lki() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let creature = CardDefinitionBuilder::new(CardId::new(), "History Creature")
            .card_types(vec![CardType::Creature])
            .build();
        let instant = CardDefinitionBuilder::new(CardId::new(), "History Instant")
            .card_types(vec![CardType::Instant])
            .build();

        let alice_first = game.create_object_from_definition(&creature, alice, Zone::Library);
        let alice_second = game.create_object_from_definition(&creature, alice, Zone::Hand);
        let bob_permanent = game.create_object_from_definition(&creature, bob, Zone::Library);
        let alice_instant = game.create_object_from_definition(&instant, alice, Zone::Library);

        for (object, from) in [
            (alice_first, Zone::Library),
            (alice_second, Zone::Hand),
            (bob_permanent, Zone::Library),
            (alice_instant, Zone::Library),
        ] {
            let snapshot = ObjectSnapshot::from_object(
                game.object(object).expect("history object should exist"),
                &game,
            );
            let event = TriggerEvent::new_with_provenance(
                ZoneChangeEvent::with_cause(
                    object,
                    from,
                    Zone::Graveyard,
                    EventCause::effect(),
                    Some(snapshot),
                ),
                ProvNodeId::default(),
            );
            game.record_turn_history_event(&event);
        }

        let query = TurnHistoryCount::Descended(PlayerFilter::You);
        let alice_ctx = crate::filter::FilterContext::new(alice);
        let bob_ctx = crate::filter::FilterContext::new(bob);
        assert_eq!(
            resolve_turn_history_count(&game, &query, &alice_ctx, None),
            2
        );
        assert_eq!(resolve_turn_history_count(&game, &query, &bob_ctx, None), 1);
    }

    #[test]
    fn graveyard_card_history_uses_arrival_while_deaths_use_departure() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let permanent = CardDefinitionBuilder::new(CardId::new(), "Animated land")
            .card_types(vec![CardType::Creature, CardType::Land])
            .build();
        let land = CardDefinitionBuilder::new(CardId::new(), "Land")
            .card_types(vec![CardType::Land])
            .build();
        let before = game.create_object_from_definition(&permanent, alice, Zone::Battlefield);
        let after = game.create_object_from_definition(&land, alice, Zone::Graveyard);
        let mut event = ZoneChangeEvent::with_cause(
            before, Zone::Battlefield, Zone::Graveyard, EventCause::effect(),
            Some(ObjectSnapshot::from_object(game.object(before).unwrap(), &game)),
        );
        event.result_objects.push(after);
        event.destination_snapshots.push(ObjectSnapshot::from_object(game.object(after).unwrap(), &game));
        game.record_turn_history_event(&TriggerEvent::new_with_provenance(event, ProvNodeId::default()));
        let ctx = crate::filter::FilterContext::new(alice);
        let count = |filter, from| resolve_turn_history_count(
            &game, &TurnHistoryCount::MovedZones { filter, from, to: Some(Zone::Graveyard) }, &ctx, None,
        );
        let mut filter = ObjectFilter::creature();
        filter.zone = None;
        assert_eq!(count(filter.clone(), Some(Zone::Battlefield)), 1);
        filter.set_explicit_card_noun(true);
        assert_eq!(count(filter, None), 0);
    }

    #[test]
    fn historical_card_arrivals_exclude_tokens_and_spell_copies_but_deaths_count_tokens() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let creature = CardDefinitionBuilder::new(CardId::new(), "History Creature")
            .card_types(vec![CardType::Creature])
            .build();
        let card = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
        let token = game.create_token_object_from_definition(&creature, alice, Zone::Battlefield);
        let copy = game.create_object_from_definition(&creature, alice, Zone::Stack);
        game.object_mut(copy).unwrap().kind = crate::object::ObjectKind::SpellCopy;
        for (object, from) in [
            (card, Zone::Battlefield),
            (token, Zone::Battlefield),
            (copy, Zone::Stack),
        ] {
            let snapshot = ObjectSnapshot::from_object(game.object(object).unwrap(), &game);
            game.record_turn_history_event(&TriggerEvent::new_with_provenance(
                ZoneChangeEvent::with_cause(
                    object, from, Zone::Graveyard, EventCause::effect(), Some(snapshot),
                ),
                ProvNodeId::default(),
            ));
        }
        let ctx = crate::filter::FilterContext::new(alice);
        let count = |query| resolve_turn_history_count(&game, &query, &ctx, None);
        let mut filter = ObjectFilter::creature();
        filter.zone = None;
        assert_eq!(count(TurnHistoryCount::MovedZones {
            filter: filter.clone(), from: Some(Zone::Battlefield), to: Some(Zone::Graveyard),
        }), 2);
        filter.set_explicit_card_noun(true);
        assert_eq!(count(TurnHistoryCount::MovedZones {
            filter, from: None, to: Some(Zone::Graveyard),
        }), 1);
        assert_eq!(count(TurnHistoryCount::PutIntoGraveyard {
            owner: PlayerFilter::You, from: vec![],
        }), 1);
    }

    #[test]
    fn graveyard_entry_from_library_history_tracks_stable_identity_and_origin() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let creature = CardDefinitionBuilder::new(CardId::new(), "History Creature")
            .card_types(vec![CardType::Creature])
            .build();
        let from_library = game.create_object_from_definition(&creature, alice, Zone::Graveyard);
        let from_hand = game.create_object_from_definition(&creature, alice, Zone::Graveyard);

        for (object, from) in [(from_library, Zone::Library), (from_hand, Zone::Hand)] {
            let snapshot = ObjectSnapshot::from_object(
                game.object(object).expect("history object should exist"),
                &game,
            );
            let event = TriggerEvent::new_with_provenance(
                ZoneChangeEvent::with_cause(
                    object,
                    from,
                    Zone::Graveyard,
                    EventCause::effect(),
                    Some(snapshot),
                ),
                ProvNodeId::default(),
            );
            game.record_turn_history_event(&event);
        }

        let library_stable = game
            .object(from_library)
            .expect("library-origin object should exist")
            .stable_id;
        let hand_stable = game
            .object(from_hand)
            .expect("hand-origin object should exist")
            .stable_id;
        assert!(
            game.turn_store
                .turn_history
                .object_was_put_into_graveyard_from_zone_this_turn(library_stable, Zone::Library)
        );
        assert!(
            !game
                .turn_store
                .turn_history
                .object_was_put_into_graveyard_from_zone_this_turn(hand_stable, Zone::Library)
        );
    }

    #[test]
    fn graveyard_incarnation_history_does_not_reuse_an_earlier_origin() {
        for origin in [Zone::Battlefield, Zone::Library] {
            let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
            let alice = PlayerId::from_index(0);
            let card = CardDefinitionBuilder::new(CardId::new(), "History Creature")
                .card_types(vec![CardType::Creature])
                .build();
            let original = game.create_object_from_definition(&card, alice, origin);
            let stable = game.object(original).unwrap().stable_id;
            let first = game
                .move_object_by_effect(original, Zone::Graveyard)
                .unwrap();
            assert!(
                game.turn_store
                    .turn_history
                    .graveyard_incarnation_entered_this_turn(first, Some(origin))
            );
            let hand = game.move_object_by_effect(first, Zone::Hand).unwrap();
            let second = game.move_object_by_effect(hand, Zone::Graveyard).unwrap();
            assert_ne!(first, second);
            assert!(
                !game
                    .turn_store
                    .turn_history
                    .graveyard_incarnation_entered_this_turn(second, Some(origin))
            );
            assert!(
                game.turn_store
                    .turn_history
                    .graveyard_incarnation_entered_this_turn(second, Some(Zone::Hand))
            );
            assert!(
                game.turn_store
                    .turn_history
                    .graveyard_incarnation_entered_this_turn(second, None)
            );
            assert!(
                game.turn_store
                    .turn_history
                    .object_was_put_into_graveyard_from_zone_this_turn(stable, origin),
                "historical stable-ID facts remain true after the card leaves"
            );
            game.take_pending_trigger_events();
            game.turn_store.turn_history.clear_for_new_turn();
            assert!(
                !game
                    .turn_store
                    .turn_history
                    .graveyard_incarnation_entered_this_turn(second, None)
            );
        }
    }

    #[test]
    fn source_damage_history_count_uses_exact_incarnation_even_when_snapshots_share_card_identity()
    {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let creature = CardDefinitionBuilder::new(CardId::new(), "History Creature")
            .card_types(vec![CardType::Creature])
            .build();
        let source = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
        let other = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
        let dealer = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
        let source_snapshot =
            ObjectSnapshot::from_object(game.object(source).expect("source should exist"), &game);
        let other_snapshot =
            ObjectSnapshot::from_object(game.object(other).expect("other should exist"), &game);

        for event in [
            DamageEvent::with_cause(
                dealer,
                DamageTarget::Object(source),
                2,
                false,
                EventCause::effect(),
            )
            .with_target_snapshot(source_snapshot.clone()),
            DamageEvent::with_cause(
                dealer,
                DamageTarget::Object(ObjectId::from_raw(u64::MAX - 1)),
                3,
                false,
                EventCause::effect(),
            )
            .with_target_snapshot(source_snapshot.clone()),
            DamageEvent::with_cause(
                dealer,
                DamageTarget::Object(other),
                7,
                false,
                EventCause::effect(),
            )
            .with_target_snapshot(other_snapshot),
        ] {
            let event = TriggerEvent::new_with_provenance(event, ProvNodeId::default());
            game.record_turn_history_event(&event);
        }

        let mut ctx = crate::filter::FilterContext::new(alice);
        ctx.source_snapshot = Some(source_snapshot);
        assert_eq!(
            resolve_turn_history_count(&game, &TurnHistoryCount::DamageDealtToSource, &ctx, None,),
            2
        );
        let graveyard = game.move_object_by_effect(source, Zone::Graveyard).unwrap();
        let returned = game
            .move_object_by_effect(graveyard, Zone::Battlefield)
            .unwrap();
        assert_eq!(
            resolve_turn_history_count(&game, &TurnHistoryCount::DamageDealtToSource, &ctx, None),
            2,
            "the old source snapshot still names the departed incarnation"
        );
        let returned_ctx = game.filter_context_for(alice, Some(returned));
        assert_eq!(
            resolve_turn_history_count(
                &game,
                &TurnHistoryCount::DamageDealtToSource,
                &returned_ctx,
                None
            ),
            0,
            "the returned card is a new source with no damage history"
        );
    }
}

/// Whether a last-known snapshot had `subtype`, counting changeling: a
/// creature with changeling is every creature type (CR 702.73a).
fn snapshot_had_subtype(snapshot: &ObjectSnapshot, subtype: Subtype, game: &GameState) -> bool {
    snapshot.subtypes.contains(&subtype)
        || (game.admitted_subtype(subtype).is_creature_type()
            && snapshot.card_types.contains(&CardType::Creature)
            && snapshot.has_static_ability_id(crate::static_abilities::StaticAbilityId::Changeling))
}

#[cfg(test)]
mod passive_blocked_history_tests {
    use super::*;
    #[test]
    fn passive_history_uses_attacker_identity_and_expires_at_turn_boundary() {
        let mut history = TurnHistory::default();
        let attacker = ObjectId::from_raw(101);
        let blocker = ObjectId::from_raw(102);
        let event = TriggerEvent::new_with_provenance(
            CreatureBlockedEvent::new(blocker, attacker),
            ProvNodeId::default(),
        );
        history.record_event(&event, None, None);
        assert!(history.creature_was_blocked_this_turn(attacker));
        assert!(!history.creature_was_blocked_this_turn(blocker));
        assert!(history.creature_blocked_this_turn(blocker));
        assert!(
            !history.creature_was_blocked_this_turn(ObjectId::from_raw(103)),
            "new incarnation has no earlier block"
        );
        history.clear_for_new_turn();
        assert!(!history.creature_was_blocked_this_turn(attacker));
        let event = TriggerEvent::new_with_provenance(
            crate::events::CreatureBecameBlockedEvent::new(attacker, 0),
            ProvNodeId::default(),
        );
        history.record_event(&event, None, None);
        assert!(
            history.creature_was_blocked_this_turn(attacker),
            "an effect can make an attacker blocked without a blocker"
        );
    }
}

#[cfg(test)]
mod draw_scalar_tests {
    // Source-only regression coverage: intentionally unrun during this repair.
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::continuous::{
        CalculationContext, ContinuousEffect, ContinuousEffectManager, EffectTarget,
        Modification, PtSublayer,
    };
    use crate::continuous::value_context::LayerValueContext;
    use crate::effect::Value;
    use crate::effects::ExecutionContext;
    use crate::effects::helpers::value_eval::{self, EvaluationContext};
    use crate::filter::PlayerFilter;
    use crate::ids::CardId;

    fn fixture() -> (GameState, ObjectId, PlayerId, PlayerId) {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = CardBuilder::new(CardId::new(), "Draw scalar source")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(0, 3))
            .build();
        let source = game.create_object_from_card(&card, alice, Zone::Battlefield);
        (game, source, alice, bob)
    }

    fn draw(player: PlayerId, count: usize) -> TriggerEvent {
        TriggerEvent::new_with_provenance(
            CardsDrawnEvent::new(player, vec![ObjectId::from_raw(900); count], false),
            ProvNodeId::default(),
        )
    }

    fn count(player: PlayerFilter) -> Value {
        Value::TurnHistoryCount(TurnHistoryCount::CardsDrawn(player))
    }

    #[test]
    fn draw_values_share_player_filtering_staged_projection_and_real_empty_zero() {
        let (mut game, source, alice, bob) = fixture();
        let zero_values = [count(PlayerFilter::You), Value::MaxCardsDrawnThisTurn(PlayerFilter::Any)];
        let execution = ExecutionContext::new_default(source, alice);
        for value in &zero_values {
            assert_eq!(value_eval::resolve(value,
                &EvaluationContext::execution_context(&game, &execution)).unwrap(), 0);
        }
        game.turn_store.turn_history.record_event(&draw(alice, 2), None, None);
        game.turn_store.turn_history.record_event(&draw(bob, 3), None, None);
        game.turn_store.turn_history.record_event(&draw(alice, 0), None, None);
        let staged = draw(alice, 4);
        game.turn_store.turn_history.stage_event(&staged, None, None);
        for committed in [false, true] {
            if committed {
                game.turn_store.turn_history.record_event(&staged, None, None);
            }
            let effects = ContinuousEffectManager::new();
            let calculation = CalculationContext {
                objects: game.objects_map(), effects: &effects, battlefield: &game.battlefield,
                game: &game, current_object: source,
            };
            for (value, expected) in [
                (count(PlayerFilter::You), 6),
                (count(PlayerFilter::Opponent), 3),
                (count(PlayerFilter::Any), 9),
                (Value::MaxCardsDrawnThisTurn(PlayerFilter::Any), 6),
                (Value::MaxCardsDrawnThisTurn(PlayerFilter::Opponent), 3),
            ] {
                assert_eq!(value_eval::resolve(&value,
                    &EvaluationContext::execution_context(&game, &execution)).unwrap(), expected);
                assert_eq!(value_eval::resolve_continuous(&value,
                    LayerValueContext::new(&calculation, source, alice)), expected);
            }
        }
        game.turn_store.turn_history.clear_for_new_turn();
        for value in &zero_values {
            assert_eq!(value_eval::resolve(value,
                &EvaluationContext::execution_context(&game, &execution)).unwrap(), 0);
        }
    }

    #[test]
    fn draw_maximum_requires_a_player_and_does_not_invent_zero_for_missing_players() {
        let (game, source, alice, _) = fixture();
        assert!(game.turn_store.turn_history.max_cards_drawn_for_players_wide(&[]).is_err());
        let missing = PlayerId::from_index(99);
        let value = Value::MaxCardsDrawnThisTurn(PlayerFilter::Specific(missing));
        let execution = ExecutionContext::new_default(source, alice);
        assert!(matches!(value_eval::resolve_wide(&value,
            &EvaluationContext::execution_context(&game, &execution)),
            Err(ExecutionError::PlayerNotFound(id)) if id == missing));
        let effects = ContinuousEffectManager::new();
        let calculation = CalculationContext {
            objects: game.objects_map(), effects: &effects, battlefield: &game.battlefield,
            game: &game, current_object: source,
        };
        let mut range_error = None;
        let mut evidence_error = None;
        value_eval::resolve_continuous_characteristic(&value,
            LayerValueContext::new(&calculation, source, alice),
            &mut range_error, &mut evidence_error);
        assert!(range_error.is_none());
        assert!(evidence_error.is_some(), "an unavailable maximum cannot publish zero");
    }

    #[test]
    fn draw_count_requires_its_controller_but_valid_empty_history_remains_zero() {
        let (game, source, alice, _) = fixture();
        let missing = PlayerId::from_index(99);
        let value = count(PlayerFilter::You);
        let valid = ExecutionContext::new_default(source, alice);
        assert_eq!(value_eval::resolve(&value,
            &EvaluationContext::execution_context(&game, &valid)).unwrap(), 0);
        let invalid = ExecutionContext::new_default(source, missing);
        assert!(matches!(value_eval::resolve(&value,
            &EvaluationContext::execution_context(&game, &invalid)),
            Err(ExecutionError::PlayerNotFound(player)) if player == missing));
        let effects = ContinuousEffectManager::new();
        let calculation = CalculationContext {
            objects: game.objects_map(), effects: &effects, battlefield: &game.battlefield,
            game: &game, current_object: source,
        };
        let mut range_error = None;
        let mut evidence_error = None;
        value_eval::resolve_continuous_characteristic(&value,
            LayerValueContext::new(&calculation, source, missing),
            &mut range_error, &mut evidence_error);
        assert!(range_error.is_none() && evidence_error.is_some());
    }

    #[test]
    fn draw_aggregation_exceeds_u32_without_allocating_billions_of_cards() {
        assert_eq!(checked_draw_history_total([]).unwrap(), 0);
        assert_eq!(checked_draw_history_total([i32::MAX as usize, i32::MAX as usize, 2]).unwrap(),
            i64::from(u32::MAX) + 1);
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn draw_aggregation_saturates_past_the_wide_range() {
        assert_eq!(checked_draw_history_total([i64::MAX as usize]).unwrap(), i64::MAX);
        assert_eq!(checked_draw_history_total([i64::MAX as usize, 1]).unwrap(), i64::MAX);
        assert_eq!(checked_draw_history_total([usize::MAX]).unwrap(), i64::MAX);
    }

    #[test]
    fn draw_interpreter_keeps_large_leaves_wide_through_arithmetic_and_checked_cdas() {
        let (mut game, source, alice, bob) = fixture();
        // A bounded aggregate fixture shares one immutable batch payload across
        // many ledger entries. It exercises the actual interpreter above u32::MAX
        // without allocating billions of card IDs; normal ingestion and staged
        // deduplication are covered separately above.
        let batch = Arc::new(TurnEventRecord {
            event: draw(alice, 1 << 16), object_snapshot: None, source_snapshot: None,
        });
        for _ in 0..(1 << 16) {
            game.turn_store.turn_history.event_records.push_shared(batch.clone());
        }
        game.turn_store.turn_history.record_event(&draw(bob, 5), None, None);
        let exact = i64::from(u32::MAX) + 1;
        let maximum = Value::MaxCardsDrawnThisTurn(PlayerFilter::Any);
        let execution = ExecutionContext::new_default(source, alice);
        let effects = ContinuousEffectManager::new();
        let calculation = CalculationContext {
            objects: game.objects_map(), effects: &effects, battlefield: &game.battlefield,
            game: &game, current_object: source,
        };
        for value in [count(PlayerFilter::You), maximum.clone()] {
            assert_eq!(value_eval::resolve_wide(&value,
                &EvaluationContext::execution_context(&game, &execution)).unwrap(), exact);
            // Narrowing to the signed scalar saturates instead of failing.
            assert_eq!(value_eval::resolve(&value,
                &EvaluationContext::execution_context(&game, &execution)).unwrap(), i32::MAX);
            let mut range_error = None;
            let mut evidence_error = None;
            assert_eq!(value_eval::resolve_continuous_characteristic(&value,
                LayerValueContext::new(&calculation, source, alice),
                &mut range_error, &mut evidence_error), i32::MAX);
            assert!(range_error.is_none());
            assert!(evidence_error.is_none());
        }
        let difference = Value::Add(Box::new(count(PlayerFilter::Any)),
            Box::new(Value::Scaled(Box::new(maximum.clone()), -1)));
        for (value, expected) in [
            (difference, 5),
            (Value::DividedRoundedDown(Box::new(count(PlayerFilter::You)), 4), 1_073_741_824),
        ] {
            assert_eq!(value_eval::resolve(&value,
                &EvaluationContext::execution_context(&game, &execution)).unwrap(), expected);
            let mut range_error = None;
            let mut evidence_error = None;
            assert_eq!(value_eval::resolve_continuous_characteristic(&value,
                LayerValueContext::new(&calculation, source, alice),
                &mut range_error, &mut evidence_error), expected);
            assert!(range_error.is_none() && evidence_error.is_none());
        }
        let arithmetic_overflow = Value::Add(
            Box::new(Value::Scaled(Box::new(maximum.clone()), i32::MAX)),
            Box::new(maximum.clone()),
        );
        assert_eq!(value_eval::resolve_wide(&arithmetic_overflow,
            &EvaluationContext::execution_context(&game, &execution)).unwrap(), i64::MAX,
            "wide arithmetic saturates");

        // Knowledge Is Power's admitted Dynamic anthem must retain this same
        // checked leaf through its generated layer-7c modification.
        let mut anthem_game = game.clone();
        let draw_count = count(PlayerFilter::You);
        let anthem = crate::static_abilities::Anthem::new(
            crate::target::ObjectFilter::creature().you_control(), 0, 0,
        ).with_values(
            crate::static_abilities::AnthemValue::Dynamic(draw_count.clone()),
            crate::static_abilities::AnthemValue::Dynamic(draw_count),
        );
        let definition = crate::cards::CardDefinitionBuilder::new(CardId::new(), "Draw-history anthem")
            .card_types(vec![CardType::Enchantment])
            .with_ability(crate::ability::Ability::static_ability(
                crate::static_abilities::StaticAbility::new(anthem),
            )).build();
        anthem_game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let saturated = anthem_game.try_current_characteristics(source).unwrap().unwrap();
        assert_eq!((saturated.power, saturated.toughness), (Some(i32::MAX), Some(i32::MAX)));
        anthem_game.next_turn();
        anthem_game.record_turn_history_event(&draw(alice, 2));
        let recovered = anthem_game.try_current_characteristics(source).unwrap().unwrap();
        assert_eq!((recovered.power, recovered.toughness), (Some(2), Some(5)));

        game.effect_store.continuous_effects.add_effect(ContinuousEffect::new(
            source, alice, EffectTarget::Specific(source), Modification::SetPower {
                value: maximum, sublayer: PtSublayer::CharacteristicDefining,
            },
        ));
        let saturated = game.try_current_characteristics(source).unwrap().unwrap();
        assert_eq!(saturated.power, Some(i32::MAX), "checked CDA queries publish the saturated scalar");
    }
}

#[cfg(test)]
mod scoped_combat_subtype_history_tests {
    use super::*;
    use crate::ability::Ability;
    use crate::cards::CardDefinitionBuilder;
    use crate::ids::CardId;
    use crate::static_abilities::StaticAbility;
    use crate::types::SubtypeFamily;
    use ironsmith_core::custom_subtypes::CustomSubtype;

    #[test]
    fn combat_history_uses_game_local_family_associations_and_event_time_changeling() {
        let narrow = Subtype::Custom(CustomSubtype::new("Archive", SubtypeFamily::Artifact).unwrap());
        let creature = Subtype::Custom(CustomSubtype::new("Archive", SubtypeFamily::Creature).unwrap());
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut artifact_game = GameState::new(vec!["A".into(), "B".into()], 20);
        let mut creature_game = GameState::new(vec!["A".into(), "B".into()], 20);
        let artifact = CardDefinitionBuilder::new(CardId::new(), "Artifact vocabulary")
            .card_types(vec![CardType::Artifact]).subtypes(vec![narrow]).build();
        let creature_card = CardDefinitionBuilder::new(CardId::new(), "Creature vocabulary")
            .card_types(vec![CardType::Creature]).subtypes(vec![creature]).build();
        artifact_game.create_object_from_definition(&artifact, alice, Zone::Battlefield);
        creature_game.create_object_from_definition(&creature_card, alice, Zone::Battlefield);
        let dealer = CardDefinitionBuilder::new(CardId::new(), "Event-time changeling")
            .card_types(vec![CardType::Creature])
            .with_ability(Ability::static_ability(StaticAbility::changeling())).build();
        let source = artifact_game.create_object_from_definition(&dealer, alice, Zone::Battlefield);
        let snapshot = ObjectSnapshot::from_object(artifact_game.object(source).unwrap(), &artifact_game);
        let event = TriggerEvent::new_with_provenance(DamageEvent::with_cause(
            source, DamageTarget::Player(bob), 1, true, crate::events::EventCause::effect()), ProvNodeId::default());
        let mut history = TurnHistory::default();
        history.record_event(&event, None, Some(snapshot.clone()));
        assert!(!history.player_dealt_combat_damage_to_player_with_subtype_this_turn(alice, narrow, &artifact_game).unwrap());
        assert!(history.player_dealt_combat_damage_to_player_with_subtype_this_turn(alice, narrow, &creature_game).unwrap());
        assert!(history.player_dealt_combat_damage_to_player_with_any_subtype_this_turn(alice, &[narrow], &creature_game).unwrap());
        assert!(history.player_dealt_combat_damage_to_player_with_subtype_or_commander_this_turn(alice, narrow, &creature_game).unwrap());
        artifact_game.create_object_from_definition(&creature_card, alice, Zone::Battlefield);
        artifact_game.move_object(source, Zone::Graveyard, crate::events::EventCause::effect()).unwrap();
        assert!(history.player_dealt_combat_damage_to_player_with_subtype_this_turn(alice, narrow, &artifact_game).unwrap());
        // The current family universe cannot invent an event-time creature.
        let mut artifact_snapshot = snapshot;
        artifact_snapshot.card_types = vec![CardType::Artifact];
        assert!(!snapshot_had_subtype(&artifact_snapshot, narrow, &creature_game));
    }
}
