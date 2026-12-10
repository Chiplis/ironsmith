//! Probe-only text provenance, installed as `ironsmith_core::provenance` in
//! the probe worktree. Every instrumented `format!`, string-literal
//! `.to_string()` and literal rewrite reports the text it produced; while
//! recording is on for the current thread, each report is kept in emission
//! order so a phrase in the final card text can be traced to the code that
//! first produced it.

use std::cell::{Cell, RefCell};

#[derive(Clone, Debug)]
pub struct Record {
    /// 'f' format!, 'l' literal, 'r' literal rewrite (text after the rewrite).
    pub kind: char,
    pub file: &'static str,
    pub line: u32,
    pub text: String,
    /// For rewrites: the needle and its replacement.
    pub rewrite: Option<(String, String)>,
}

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static LOG: RefCell<Vec<Record>> = const { RefCell::new(Vec::new()) };
}

/// Start (true) or stop (false) recording on this thread.
pub fn enable(on: bool) {
    ON.with(|cell| cell.set(on));
}

/// Take everything recorded on this thread so far.
pub fn take() -> Vec<Record> {
    LOG.with(|log| std::mem::take(&mut *log.borrow_mut()))
}

#[inline]
pub fn record(kind: char, file: &'static str, line: u32, text: &str) {
    if ON.with(Cell::get) {
        LOG.with(|log| {
            log.borrow_mut().push(Record { kind, file, line, text: text.to_string(), rewrite: None })
        });
    }
}

#[inline]
pub fn record_rewrite(file: &'static str, line: u32, from: &str, to: &str, text: &str) {
    if ON.with(Cell::get) {
        LOG.with(|log| {
            log.borrow_mut().push(Record {
                kind: 'r',
                file,
                line,
                text: text.to_string(),
                rewrite: Some((from.to_string(), to.to_string())),
            })
        });
    }
}
