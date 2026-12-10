//! Probe-only instrumentation: records which literal string rewrites fire,
//! on which cards, and on which rendering surface.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::sync::Mutex;

const SAMPLE_CAP: usize = 400;

thread_local! {
    static CARD: RefCell<Option<String>> = const { RefCell::new(None) };
    // 0 = neither (scoring/oracle normalization), 1 = display, 2 = audit.
    static SURFACE: Cell<u8> = const { Cell::new(0) };
}

#[derive(Default)]
struct Site {
    hits: [u64; 3],
    cards: BTreeSet<String>,
    cards_overflow: bool,
    cards_by_surface: [BTreeSet<String>; 3],
}

static SITES: Mutex<Option<HashMap<(&'static str, u32), Site>>> = Mutex::new(None);

pub fn set_card(name: Option<String>) {
    CARD.with(|card| *card.borrow_mut() = name);
}

pub struct SurfaceGuard(Option<u8>);

impl Drop for SurfaceGuard {
    fn drop(&mut self) {
        if let Some(previous) = self.0 {
            SURFACE.with(|surface| surface.set(previous));
        }
    }
}

/// Mark the outermost rendering surface for the rewrites below it.
pub fn enter_surface(kind: u8) -> SurfaceGuard {
    SURFACE.with(|surface| {
        let previous = surface.get();
        if previous == 0 {
            surface.set(kind);
            SurfaceGuard(Some(previous))
        } else {
            SurfaceGuard(None)
        }
    })
}

fn record(file: &'static str, line: u32) {
    let surface = SURFACE.with(Cell::get) as usize;
    let card = CARD.with(|card| card.borrow().clone());
    let mut sites = SITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let site = sites.get_or_insert_with(HashMap::new).entry((file, line)).or_default();
    site.hits[surface] += 1;
    if let Some(card) = card {
        if site.cards_by_surface[surface].len() < SAMPLE_CAP {
            site.cards_by_surface[surface].insert(card.clone());
        }
        if site.cards.len() < SAMPLE_CAP {
            site.cards.insert(card);
        } else if !site.cards.contains(&card) {
            site.cards_overflow = true;
        }
    }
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
        if !from.is_empty() && from != to && self.contains(from) {
            record(file, line);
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
        if !from.is_empty() && from != to && count > 0 && self.contains(from) {
            record(file, line);
        }
        self.replacen(from, to, count)
    }
}

/// TSV: file, line, display/audit/other hit counts, distinct cards (capped),
/// distinct cards per surface, sample of card names.
pub fn dump(path: &str) -> std::io::Result<()> {
    let sites = SITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut out = std::fs::File::create(path)?;
    writeln!(
        out,
        "file\tline\tdisplay_hits\taudit_hits\tother_hits\tcards\tcards_overflow\tdisplay_cards\taudit_cards\tother_cards\tsample"
    )?;
    if let Some(sites) = sites.as_ref() {
        let mut keys = sites.keys().collect::<Vec<_>>();
        keys.sort();
        for key in keys {
            let site = &sites[key];
            let sample = site.cards.iter().take(12).cloned().collect::<Vec<_>>().join(" | ");
            writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                key.0,
                key.1,
                site.hits[1],
                site.hits[2],
                site.hits[0],
                site.cards.len(),
                site.cards_overflow,
                site.cards_by_surface[1].len(),
                site.cards_by_surface[2].len(),
                site.cards_by_surface[0].len(),
                sample
            )?;
        }
    }
    Ok(())
}
