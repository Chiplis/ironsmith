//! Probe-only instrumentation, installed as `inspect_probe.rs` in a probe
//! worktree: counts how often each literal string inspection is evaluated and
//! how often it matches, records the cards it matches on, and lets the caller
//! switch sites off on the current thread so they answer "no match", as if the
//! literal never occurred in the inspected text.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Mutex;

/// (file!(), line!(), method, needle)
pub type SiteKey = (&'static str, u32, &'static str, &'static str);

#[derive(Default, Clone)]
pub struct SiteStats {
    pub calls: u64,
    pub fires: u64,
    pub call_cards: u32,
    /// Cards where every evaluation matched.
    pub always_cards: u32,
    pub fired_cards: Vec<u32>,
}

thread_local! {
    static CARD: Cell<Option<u32>> = const { Cell::new(None) };
    // Keyed by literal addresses (cheap to hash); merged by value on flush.
    static LOCAL: RefCell<HashMap<(usize, u32, usize, usize), (SiteKey, u64, u64)>> = RefCell::new(HashMap::new());
    static DISABLED: RefCell<Vec<(String, u32, String, String)>> = const { RefCell::new(Vec::new()) };
    static ANY_DISABLED: Cell<bool> = const { Cell::new(false) };
}

static SITES: Mutex<Option<HashMap<SiteKey, SiteStats>>> = Mutex::new(None);

/// Card (by index) whose inspections are recorded; `None` flushes and stops.
pub fn set_card(card: Option<u32>) {
    let previous = CARD.with(|cell| cell.replace(card));
    let local = LOCAL.with(|local| std::mem::take(&mut *local.borrow_mut()));
    let Some(previous) = previous else {
        return;
    };
    if local.is_empty() {
        return;
    }
    let mut sites = SITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let sites = sites.get_or_insert_with(HashMap::new);
    let mut merged: HashMap<SiteKey, (u64, u64)> = HashMap::new();
    for (_, (key, calls, fires)) in local {
        let entry = merged.entry(key).or_insert((0, 0));
        entry.0 += calls;
        entry.1 += fires;
    }
    for (key, (calls, fires)) in merged {
        let site = sites.entry(key).or_default();
        site.calls += calls;
        site.fires += fires;
        site.call_cards += 1;
        if fires == calls {
            site.always_cards += 1;
        }
        if fires > 0 {
            site.fired_cards.push(previous);
        }
    }
}

/// Switch sites (file, line, method, needle) off on this thread.
pub fn set_disabled(sites: Vec<(String, u32, String, String)>) {
    ANY_DISABLED.with(|any| any.set(!sites.is_empty()));
    DISABLED.with(|disabled| *disabled.borrow_mut() = sites);
}

pub fn stats() -> Vec<(SiteKey, SiteStats)> {
    let sites = SITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut out: Vec<(SiteKey, SiteStats)> = sites
        .as_ref()
        .map(|map| map.iter().map(|(key, site)| (*key, site.clone())).collect())
        .unwrap_or_default();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[inline]
fn off(file: &'static str, line: u32, method: &'static str, needle: &'static str) -> bool {
    if !ANY_DISABLED.with(Cell::get) {
        return false;
    }
    DISABLED.with(|disabled| {
        disabled
            .borrow()
            .iter()
            .any(|(f, l, m, n)| *l == line && m == method && f == file && n == needle)
    })
}

#[inline]
fn record(file: &'static str, line: u32, method: &'static str, needle: &'static str, fired: bool) {
    if CARD.with(Cell::get).is_none() {
        return;
    }
    LOCAL.with(|local| {
        let mut local = local.borrow_mut();
        let entry = local
            .entry((file.as_ptr() as usize, line, method.as_ptr() as usize, needle.as_ptr() as usize))
            .or_insert(((file, line, method, needle), 0, 0));
        entry.1 += 1;
        entry.2 += u64::from(fired);
    });
}

const NEVER: &str = "\u{0}\u{0}inspect-probe-off\u{0}";

pub trait ProbeInspect {
    fn probe_starts_with(&self, file: &'static str, line: u32, needle: &'static str) -> bool;
    fn probe_ends_with(&self, file: &'static str, line: u32, needle: &'static str) -> bool;
    fn probe_contains(&self, file: &'static str, line: u32, needle: &'static str) -> bool;
    fn probe_eq_ignore_ascii_case(&self, file: &'static str, line: u32, needle: &'static str) -> bool;
    fn probe_strip_prefix(&self, file: &'static str, line: u32, needle: &'static str) -> Option<&str>;
    fn probe_strip_suffix(&self, file: &'static str, line: u32, needle: &'static str) -> Option<&str>;
    fn probe_split_once(&self, file: &'static str, line: u32, needle: &'static str) -> Option<(&str, &str)>;
    fn probe_rsplit_once(&self, file: &'static str, line: u32, needle: &'static str) -> Option<(&str, &str)>;
    fn probe_find(&self, file: &'static str, line: u32, needle: &'static str) -> Option<usize>;
    fn probe_rfind(&self, file: &'static str, line: u32, needle: &'static str) -> Option<usize>;
    fn probe_trim_start_matches(&self, file: &'static str, line: u32, needle: &'static str) -> &str;
    fn probe_trim_end_matches(&self, file: &'static str, line: u32, needle: &'static str) -> &str;
    fn probe_split<'a>(&'a self, file: &'static str, line: u32, needle: &'static str) -> std::str::Split<'a, &'static str>;
    fn probe_matches<'a>(&'a self, file: &'static str, line: u32, needle: &'static str) -> std::str::Matches<'a, &'static str>;
}

macro_rules! boolean {
    ($name:ident, $method:ident, $label:literal) => {
        #[inline]
        fn $name(&self, file: &'static str, line: u32, needle: &'static str) -> bool {
            if off(file, line, $label, needle) {
                return false;
            }
            let out = self.$method(needle);
            record(file, line, $label, needle, out);
            out
        }
    };
}

macro_rules! optional {
    ($name:ident, $method:ident, $label:literal, $ret:ty) => {
        #[inline]
        fn $name(&self, file: &'static str, line: u32, needle: &'static str) -> Option<$ret> {
            if off(file, line, $label, needle) {
                return None;
            }
            let out = self.$method(needle);
            record(file, line, $label, needle, out.is_some());
            out
        }
    };
}

impl ProbeInspect for str {
    boolean!(probe_starts_with, starts_with, "starts_with");
    boolean!(probe_ends_with, ends_with, "ends_with");
    boolean!(probe_contains, contains, "contains");
    boolean!(probe_eq_ignore_ascii_case, eq_ignore_ascii_case, "eq_ignore_ascii_case");
    optional!(probe_strip_prefix, strip_prefix, "strip_prefix", &str);
    optional!(probe_strip_suffix, strip_suffix, "strip_suffix", &str);
    optional!(probe_split_once, split_once, "split_once", (&str, &str));
    optional!(probe_rsplit_once, rsplit_once, "rsplit_once", (&str, &str));
    optional!(probe_find, find, "find", usize);
    optional!(probe_rfind, rfind, "rfind", usize);

    #[inline]
    fn probe_trim_start_matches(&self, file: &'static str, line: u32, needle: &'static str) -> &str {
        if off(file, line, "trim_start_matches", needle) {
            return self;
        }
        let out = self.trim_start_matches(needle);
        record(file, line, "trim_start_matches", needle, out.len() != self.len());
        out
    }

    #[inline]
    fn probe_trim_end_matches(&self, file: &'static str, line: u32, needle: &'static str) -> &str {
        if off(file, line, "trim_end_matches", needle) {
            return self;
        }
        let out = self.trim_end_matches(needle);
        record(file, line, "trim_end_matches", needle, out.len() != self.len());
        out
    }

    #[inline]
    fn probe_split<'a>(&'a self, file: &'static str, line: u32, needle: &'static str) -> std::str::Split<'a, &'static str> {
        if off(file, line, "split", needle) {
            return self.split(NEVER);
        }
        record(file, line, "split", needle, self.contains(needle));
        self.split(needle)
    }

    #[inline]
    fn probe_matches<'a>(&'a self, file: &'static str, line: u32, needle: &'static str) -> std::str::Matches<'a, &'static str> {
        if off(file, line, "matches", needle) {
            return self.matches(NEVER);
        }
        record(file, line, "matches", needle, self.contains(needle));
        self.matches(needle)
    }
}
