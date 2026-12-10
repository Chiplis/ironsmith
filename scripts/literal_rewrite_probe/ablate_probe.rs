//! Ablation-only instrumentation, installed as `replace_probe.rs` in a probe
//! worktree: records the full set of cards each literal rewrite fires on, and
//! lets the caller switch one rewrite off on the current thread so it returns
//! its input unchanged, as if the call were deleted. Each rewrite that
//! fires also reports its result to `ironsmith_core::provenance`.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

thread_local! {
    static CARD: RefCell<Option<String>> = const { RefCell::new(None) };
    static DISABLED: RefCell<Vec<(String, u32, String)>> = const { RefCell::new(Vec::new()) };
}

static FIRED: Mutex<Option<HashMap<(&'static str, u32, String), BTreeSet<String>>>> = Mutex::new(None);

/// Card whose rewrites are recorded; `None` stops recording on this thread.
pub fn set_card(name: Option<String>) {
    CARD.with(|card| *card.borrow_mut() = name);
}

/// Switch sites (file!() path, line, needle) off on this thread.
pub fn set_disabled(sites: Vec<(String, u32, String)>) {
    DISABLED.with(|disabled| *disabled.borrow_mut() = sites);
}

/// Cards the site fired on while recording.
pub fn fired(file: &str, line: u32, needle: &str) -> BTreeSet<String> {
    let fired = FIRED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    fired
        .as_ref()
        .and_then(|map| {
            map.iter()
                .find(|((f, l, n), _)| *f == file && *l == line && n == needle)
                .map(|(_, cards)| cards.clone())
        })
        .unwrap_or_default()
}

/// Every recorded site (file, line, needle) with all the cards it fired on.
pub fn fired_all() -> Vec<(String, u32, String, Vec<String>)> {
    let fired = FIRED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut out = fired
        .as_ref()
        .map(|map| {
            map.iter()
                .map(|((f, l, n), cards)| (f.to_string(), *l, n.clone(), cards.iter().cloned().collect()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn disabled(file: &'static str, line: u32, from: &str) -> bool {
    DISABLED.with(|disabled| {
        disabled
            .borrow()
            .iter()
            .any(|(f, l, n)| *l == line && f == file && n == from)
    })
}

fn record(file: &'static str, line: u32, from: &str) {
    let Some(card) = CARD.with(|card| card.borrow().clone()) else {
        return;
    };
    let mut fired = FIRED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    fired.get_or_insert_with(HashMap::new).entry((file, line, from.to_string())).or_default().insert(card);
}

pub trait ProbeReplace {
    fn probe_replace(&self, file: &'static str, line: u32, from: &str, to: &str) -> String;
    fn probe_replacen(
        &self,
        file: &'static str,
        line: u32,
        from: &str,
        to: &str,
        count: usize,
    ) -> String;
}

impl ProbeReplace for str {
    fn probe_replace(&self, file: &'static str, line: u32, from: &str, to: &str) -> String {
        if disabled(file, line, from) {
            return self.to_string();
        }
        if !from.is_empty() && from != to && self.contains(from) {
            record(file, line, from);
            let out = self.replace(from, to);
            ironsmith_core::provenance::record_rewrite(file, line, from, to, &out);
            return out;
        }
        self.replace(from, to)
    }

    fn probe_replacen(
        &self,
        file: &'static str,
        line: u32,
        from: &str,
        to: &str,
        count: usize,
    ) -> String {
        if disabled(file, line, from) {
            return self.to_string();
        }
        if !from.is_empty() && from != to && count > 0 && self.contains(from) {
            record(file, line, from);
            let out = self.replacen(from, to, count);
            ironsmith_core::provenance::record_rewrite(file, line, from, to, &out);
            return out;
        }
        self.replacen(from, to, count)
    }
}

/// Kept for the probe surface hooks the instrumentation script inserts.
pub struct SurfaceGuard;

pub fn enter_surface(_kind: u8) -> SurfaceGuard {
    SurfaceGuard
}
