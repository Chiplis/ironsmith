//! Probe-only: compile every registry card the way sync_card_status_db does,
//! with the text crate's literal rewrites instrumented, and dump which
//! rewrites fired on which cards. Reads the status DB; writes nothing to it.
//!
//! usage: probe_literal_rewrites --db-path <db> --out <tsv>

use ironsmith_tools::{CardStatusDb, compile_authoritative_snapshot_from_payload};
use rayon::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut db_path = None;
    let mut out = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--db-path" => db_path = args.next(),
            "--out" => out = args.next(),
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    let db_path = db_path.ok_or("--db-path required")?;
    let out = out.ok_or("--out required")?;

    let db = CardStatusDb::open_read_only(&db_path)?;
    let cards = db.registry_corpus_cards()?;
    drop(db);
    eprintln!("compiling {} cards", cards.len());

    let pool = rayon::ThreadPoolBuilder::new()
        .stack_size(64 * 1024 * 1024)
        .build()?;
    pool.install(|| {
        cards.par_iter().for_each(|payload| {
            ironsmith_text::replace_probe::set_card(Some(payload.name.clone()));
            for face in &payload.faces {
                let _ = compile_authoritative_snapshot_from_payload(face);
            }
            ironsmith_text::replace_probe::set_card(None);
        });
    });
    ironsmith_text::replace_probe::dump(&out)?;
    eprintln!("wrote {out}");
    Ok(())
}
