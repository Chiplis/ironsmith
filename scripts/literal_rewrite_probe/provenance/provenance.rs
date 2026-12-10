//! Probe-only: where did this text come from?
//!
//! Compiles one registry card with provenance recording on and lists the
//! instrumented producers (format!, literals, literal rewrites) whose output
//! contains a phrase, in emission order. The first rows are the innermost
//! producers: the code that wrote the phrase before outer layers copied it.
//!
//! usage: provenance --db-path <db> --card <name> [--phrase <text>] [--ci] [--all]
//! Without --phrase it prints the card's compiled text and audit lines.
//! --ci matches case-insensitively; --all prints every matching record
//! instead of the first one per source site.

use ironsmith_core::provenance;
use ironsmith_tools::{CardStatusDb, compile_authoritative_snapshot_with_audit};
use std::collections::HashSet;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (mut db_path, mut card, mut phrase, mut ci, mut all) = (None, None, None, false, false);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--db-path" => db_path = args.next(),
            "--card" => card = args.next(),
            "--phrase" => phrase = args.next(),
            "--ci" => ci = true,
            "--all" => all = true,
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    let db_path = db_path.ok_or("--db-path required")?;
    let card = card.ok_or("--card required")?;
    let db = CardStatusDb::open_read_only(&db_path)?;
    let cards = db.registry_corpus_cards()?;
    drop(db);
    let payload = cards
        .iter()
        .find(|payload| payload.name == card)
        .ok_or_else(|| format!("no registry card named {card:?}"))?;

    // Card compilation runs deep recursions; give it the dump tool's stack.
    let phrase_for_thread = phrase.clone();
    let faces = payload.faces.clone();
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            for (index, face) in faces.iter().enumerate() {
                provenance::enable(true);
                let (snapshot, audit, _) = compile_authoritative_snapshot_with_audit(face);
                provenance::enable(false);
                let log = provenance::take();
                println!("=== face {index} ({} records)", log.len());
                println!("compiled text:\n{}", snapshot.compiled_text.as_deref().unwrap_or(""));
                println!("audit:\n{}", audit.join("\n"));
                let Some(phrase) = phrase_for_thread.as_deref() else { continue };
                let needle = if ci { phrase.to_lowercase() } else { phrase.to_string() };
                let hit = |text: &str| {
                    if ci { text.to_lowercase().contains(&needle) } else { text.contains(&needle) }
                };
                println!("--- producers of {phrase:?} (emission order, innermost first)");
                let mut seen = HashSet::new();
                let mut shown = 0;
                for record in &log {
                    if !hit(&record.text) {
                        continue;
                    }
                    if !all && !seen.insert((record.kind, record.file, record.line)) {
                        continue;
                    }
                    let snippet: String = record.text.chars().take(160).collect();
                    let rewrite = record
                        .rewrite
                        .as_ref()
                        .map(|(from, to)| format!("  [{from:?} -> {to:?}]"))
                        .unwrap_or_default();
                    println!("{} {}:{}{rewrite}\n    {snippet:?}", record.kind, record.file, record.line);
                    shown += 1;
                    if !all && shown >= 40 {
                        println!("... (more; pass --all)");
                        break;
                    }
                }
                if shown == 0 {
                    println!("(no instrumented producer emitted it: look for String::from, .into(), push_str or uninstrumented crates)");
                }
            }
        })?
        .join()
        .map_err(|_| "compile thread panicked")?;
    Ok(())
}
