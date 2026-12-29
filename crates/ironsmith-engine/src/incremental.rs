//! Bounded, branch-aware mutation history for derived indexes.
//!
//! Cursors are local cache identities, never gameplay IDs or serialized state.
//! Keeping an old cursor cannot keep an unbounded chain of game states alive.
use std::sync::Arc;

/// A position in one particular history branch.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ChangeCursor(std::num::NonZeroU64);

impl ChangeCursor {
    /// A branch-independent identity, never a game revision. Relaxed ordering
    /// is enough for uniqueness. Never reuse an identity after overflow.
    fn fresh() -> Self {
        use std::cell::Cell;
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
        const CHUNK: u64 = 4096;
        static NEXT_BLOCK: AtomicU64 = AtomicU64::new(1);
        thread_local! {
            static RANGE: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
        }
        let id = RANGE.with(|cell| {
            let (cur, end) = cell.get();
            if cur < end {
                cell.set((cur + 1, end));
                cur
            } else {
                let base = NEXT_BLOCK.fetch_add(CHUNK, Relaxed);
                let new_end = base.checked_add(CHUNK).expect("change cursor identities exhausted");
                cell.set((base + 1, new_end));
                base
            }
        });
        Self(std::num::NonZeroU64::new(id).expect("change cursors start at one"))
    }
}

impl std::fmt::Debug for ChangeCursor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Keep debug representations stable across games and threads.
        f.debug_tuple("ChangeCursor").field(&()).finish()
    }
}

#[derive(Clone, Debug)]
struct Entry<T> {
    before: ChangeCursor,
    value: T,
}

/// A persistent journal with cheap checkpoint clones and bounded retention.
#[derive(Clone, Debug)]
pub struct ChangeJournal<T: Clone, const LIMIT: usize = 4096> {
    current: ChangeCursor,
    entries: im::Vector<Entry<T>>,
}

impl<T: Clone, const LIMIT: usize> Default for ChangeJournal<T, LIMIT> {
    fn default() -> Self {
        Self {
            current: ChangeCursor::fresh(),
            entries: im::Vector::new(),
        }
    }
}

impl<T: Clone, const LIMIT: usize> ChangeJournal<T, LIMIT> {
    pub fn cursor(&self) -> ChangeCursor {
        self.current
    }

    pub fn record(&mut self, value: T) {
        let before = self.current;
        self.current = ChangeCursor::fresh();
        if LIMIT != 0 {
            self.entries.push_back(Entry { before, value });
            if self.entries.len() > LIMIT {
                self.entries.pop_front();
            }
        }
    }

    /// Check a dependency without collecting or reversing the intervening
    /// entries. An expired or unrelated cursor cannot prove independence.
    pub(crate) fn all_since(&self, cursor: ChangeCursor, unchanged: impl Fn(&T) -> bool) -> bool {
        if self.current == cursor {
            return true;
        }
        for entry in self.entries.iter().rev() {
            if !unchanged(&entry.value) {
                return false;
            }
            if entry.before == cursor {
                return true;
            }
        }
        false
    }

    /// Returns only the new changes, in mutation order. `None` requires a
    /// rebuild: the cursor expired, is from another game, or is on a sibling
    /// checkpoint branch. Equal numeric mutation counts cannot alias branches.
    pub fn since(&self, cursor: &ChangeCursor) -> Option<Vec<T>> {
        if self.current == *cursor {
            return Some(Vec::new());
        }
        let mut changes = Vec::new();
        for entry in self.entries.iter().rev() {
            changes.push(entry.value.clone());
            if entry.before == *cursor {
                changes.reverse();
                return Some(changes);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deltas_preserve_order_and_expire_at_the_retention_boundary() {
        let mut journal = ChangeJournal::<u32, 2>::default();
        let start = journal.cursor();
        assert_eq!(journal.since(&start), Some(vec![]));
        journal.record(1);
        let one = journal.cursor();
        journal.record(2);
        assert_eq!(journal.since(&start), Some(vec![1, 2]));
        journal.record(3);
        assert_eq!(journal.since(&start), None);
        assert_eq!(journal.since(&one), Some(vec![2, 3]));
        assert_eq!(journal.entries.len(), 2);
    }

    #[test]
    fn journal_proof_requires_an_unbroken_path_and_every_change() {
        let mut log = ChangeJournal::<u32, 2>::default();
        let root = log.cursor();
        assert!(log.all_since(root, |_| false));
        log.record(3);
        let first = log.cursor();
        let mut sibling = log.clone();
        sibling.record(4);
        log.record(4);
        assert!(!log.all_since(sibling.cursor(), |_| true));
        assert!(!log.all_since(root, |value| *value == 4));
        assert!(log.all_since(first, |value| *value == 4));
        log.record(5);
        assert!(!log.all_since(root, |_| true));
        assert!(log.all_since(first, |value| *value >= 4));
    }

    #[test]
    fn independent_threads_and_mutated_siblings_have_distinct_cursors() {
        let mut original = TrackedValue::from(vec![0u32]);
        let mut sibling = original.clone();
        let ancestor = original.cursor();
        let other = std::thread::spawn(move || {
            sibling[0] += 1;
            sibling.cursor()
        });
        original[0] += 1;
        let fork = other.join().unwrap();
        assert_ne!(fork, ancestor);
        assert_ne!(original.cursor(), ancestor);
        assert_ne!(original.cursor(), fork);
        assert_eq!(format!("{fork:?}"), format!("{ancestor:?}"));
    }

    #[test]
    fn checkpoint_branches_cannot_alias_and_common_ancestors_work() {
        let mut original = ChangeJournal::<u32>::default();
        original.record(1);
        let ancestor = original.cursor();
        let mut fork = original.clone();
        original.record(2);
        let future = original.cursor();
        fork.record(3);
        assert_eq!(fork.since(&future), None);
        assert_eq!(original.since(&fork.cursor()), None);
        assert_eq!(fork.since(&ancestor), Some(vec![3]));
        assert_eq!(original.since(&ancestor), Some(vec![2]));
        assert_eq!(ChangeJournal::<u32>::default().since(&ancestor), None);
    }
}

/// Mutation-tracked persistent object membership for derived rule restrictions.
#[derive(Debug, Clone, Default)]
pub struct ObjectSet {
    members: im::HashSet<crate::ids::ObjectId>,
    changes: ChangeJournal<crate::ids::ObjectId>,
}
impl ObjectSet {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn insert(&mut self, id: crate::ids::ObjectId) -> bool {
        if self.members.contains(&id) {
            return false;
        }
        self.members.insert(id);
        self.changes.record(id);
        true
    }
    pub fn remove(&mut self, id: &crate::ids::ObjectId) -> bool {
        if self.members.remove(id).is_none() {
            return false;
        }
        self.changes.record(*id);
        true
    }
    pub fn clear(&mut self) {
        let ids: Vec<_> = self.members.iter().copied().collect();
        for id in ids {
            self.remove(&id);
        }
    }
    pub fn retain(&mut self, mut keep: impl FnMut(&crate::ids::ObjectId) -> bool) {
        let ids: Vec<_> = self
            .members
            .iter()
            .filter(|id| !keep(id))
            .copied()
            .collect();
        for id in ids {
            self.remove(&id);
        }
    }
    pub fn cursor(&self) -> ChangeCursor {
        self.changes.cursor()
    }
    pub fn changes_since(&self, cursor: &ChangeCursor) -> Option<Vec<crate::ids::ObjectId>> {
        self.changes.since(cursor)
    }
}
impl std::ops::Deref for ObjectSet {
    type Target = im::HashSet<crate::ids::ObjectId>;
    fn deref(&self) -> &Self::Target {
        &self.members
    }
}
impl Extend<crate::ids::ObjectId> for ObjectSet {
    fn extend<T: IntoIterator<Item = crate::ids::ObjectId>>(&mut self, iter: T) {
        for id in iter {
            self.insert(id);
        }
    }
}
impl IntoIterator for ObjectSet {
    type Item = crate::ids::ObjectId;
    type IntoIter = std::vec::IntoIter<Self::Item>;
    fn into_iter(self) -> Self::IntoIter {
        self.members.iter().copied().collect::<Vec<_>>().into_iter()
    }
}

/// An opaque identity for public mutable containers whose clients need a broad
/// invalidation rather than individual deltas. Mutable access always advances
/// identity, including direct slice/index mutation through `DerefMut`.
#[derive(Debug)]
pub struct TrackedValue<T: Clone> {
    value: Arc<T>,
    cursor: ChangeCursor,
    /// Whether a retained derivation read this value (see
    /// `GameState::derived_tap_read_scope`). Never cleared by a read.
    derived_read: std::sync::atomic::AtomicBool,
}

thread_local! {
    /// Depth of running derivations whose results may be retained, across
    /// every game on this thread. A read of any tracked value while one runs
    /// is recorded on that value; a nested or cloned game only over-records.
    static DERIVED_READ_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

pub(crate) fn enter_derived_reads() {
    DERIVED_READ_DEPTH.with(|depth| depth.set(depth.get().saturating_add(1)));
}

pub(crate) fn exit_derived_reads() {
    DERIVED_READ_DEPTH.with(|depth| {
        depth.set(depth.get().saturating_sub(1));
        if depth.get() == 0 {
            DERIVED_LIFE_READ.with(|read| read.set(false));
        }
    });
}

thread_local! {
    /// Set while a derivation that read a life total, or this turn's life
    /// and damage records, is in progress. Each game whose derivation scope
    /// ends while it is set records the read (`GameState::exit_derived_tap_reads`).
    static DERIVED_LIFE_READ: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A rules expression read a player's life total or this turn's life/damage
/// history. Recorded only inside a derivation whose result is cached.
pub(crate) fn note_life_read() {
    if derived_read_in_progress() {
        DERIVED_LIFE_READ.with(|read| read.set(true));
    }
}

pub(crate) fn derived_life_read_in_progress() -> bool {
    DERIVED_LIFE_READ.with(std::cell::Cell::get)
}

fn derived_read_in_progress() -> bool {
    DERIVED_READ_DEPTH.with(|depth| depth.get() > 0)
}

impl<T: Clone> Clone for TrackedValue<T> {
    fn clone(&self) -> Self {
        // A copy taken inside a derivation can be read in place of this value.
        if derived_read_in_progress() {
            self.derived_read.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        Self {
            value: Arc::clone(&self.value),
            cursor: self.cursor,
            derived_read: std::sync::atomic::AtomicBool::new(self.derived_read()),
        }
    }
}
impl<T: Clone + Default> Default for TrackedValue<T> {
    fn default() -> Self {
        T::default().into()
    }
}
impl<T: Clone> From<T> for TrackedValue<T> {
    fn from(value: T) -> Self {
        Self {
            value: Arc::new(value),
            cursor: ChangeCursor::fresh(),
            derived_read: std::sync::atomic::AtomicBool::new(false),
        }
    }
}
impl<T: Clone> TrackedValue<T> {
    /// Whether a derivation has read this value since the flag was last taken.
    pub(crate) fn derived_read(&self) -> bool {
        self.derived_read.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub(crate) fn take_derived_read(&self) -> bool {
        self.derived_read.swap(false, std::sync::atomic::Ordering::Relaxed)
    }
    pub(crate) fn note_derived_read(&self) {
        self.derived_read.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn cursor(&self) -> ChangeCursor {
        self.cursor
    }

    /// Borrow the current identity for comparisons with an observed cursor.
    #[inline]
    pub(crate) fn cursor_ref(&self) -> &ChangeCursor {
        &self.cursor
    }
    /// Derived player fields are refreshed under an existing invalidation.
    /// They must not invalidate that refresh merely by acquiring a mutable view.
    pub(crate) fn get_mut_for_derived_update(&mut self) -> &mut T {
        Arc::make_mut(&mut self.value)
    }
}
impl<T: Clone> std::ops::Deref for TrackedValue<T> {
    type Target = T;
    fn deref(&self) -> &T {
        if derived_read_in_progress() {
            self.derived_read.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        &self.value
    }
}
impl<T: Clone> std::ops::DerefMut for TrackedValue<T> {
    fn deref_mut(&mut self) -> &mut T {
        if derived_read_in_progress() {
            self.derived_read.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.cursor = ChangeCursor::fresh();
        Arc::make_mut(&mut self.value)
    }
}
impl<'a, T: Clone> IntoIterator for &'a TrackedValue<Vec<T>> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<'a, T: Clone> IntoIterator for &'a mut TrackedValue<Vec<T>> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
impl<T: Clone> IntoIterator for TrackedValue<Vec<T>> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        Arc::unwrap_or_clone(self.value).into_iter()
    }
}

impl<T: Clone> FromIterator<T> for TrackedValue<Vec<T>> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        iter.into_iter().collect::<Vec<_>>().into()
    }
}

impl<T: Clone + PartialEq> PartialEq for TrackedValue<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.value, &other.value) || self.value == other.value
    }
}
impl<T: Clone + Eq> Eq for TrackedValue<T> {}
