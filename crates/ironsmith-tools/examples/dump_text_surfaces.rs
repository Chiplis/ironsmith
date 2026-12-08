//! Experiment-only: compile every registry card face the way
//! sync_card_status_db does and dump the authoritative snapshot (coverage,
//! compiled display text, scores) plus the semantic audit lines as JSON
//! lines, sorted by card and face. Reads the status DB; writes nothing to it.
//!
//! usage: dump_text_surfaces --db-path <db> --out <jsonl> [--shard <k>/<n>] [--cards <file>]
//! --cards keeps only the registry cards named one per line in <file>.

use ironsmith_tools::{CardStatusDb, compile_authoritative_snapshot_with_audit};
use rayon::prelude::*;
use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut db_path = None;
    let mut out = None;
    let mut shard = (0usize, 1usize);
    let mut only: Option<std::collections::HashSet<String>> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--db-path" => db_path = args.next(),
            "--out" => out = args.next(),
            "--shard" => {
                let spec = args.next().ok_or("--shard requires k/n")?;
                let (k, n) = spec.split_once('/').ok_or("--shard is k/n")?;
                shard = (k.parse()?, n.parse()?);
            }
            "--cards" => {
                let path = args.next().ok_or("--cards requires a file")?;
                only = Some(std::fs::read_to_string(path)?.lines().map(str::to_string).collect());
            }
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    let db_path = db_path.ok_or("--db-path required")?;
    let out = out.ok_or("--out required")?;

    let db = CardStatusDb::open_read_only(&db_path)?;
    let mut cards = db.registry_corpus_cards()?;
    if let Some(only) = &only {
        cards.retain(|card| only.contains(&card.name));
    }
    cards.sort_by(|a, b| a.name.cmp(&b.name));
    let cards: Vec<_> = cards
        .into_iter()
        .enumerate()
        .filter(|(index, _)| index % shard.1 == shard.0)
        .map(|(_, card)| card)
        .collect();
    drop(db);
    eprintln!("compiling {} cards", cards.len());

    let pool = rayon::ThreadPoolBuilder::new()
        .stack_size(64 * 1024 * 1024)
        .build()?;
    let mut rows: Vec<(String, usize, String)> = pool.install(|| {
        cards
            .par_iter()
            .flat_map_iter(|payload| {
                payload.faces.iter().enumerate().map(move |(index, face)| {
                    let (mut snapshot, audit, _) = compile_authoritative_snapshot_with_audit(face);
                    snapshot.compiled_card_definition = None;
                    let mut value = serde_json::to_value(&snapshot).expect("snapshot serializes");
                    value["registry_card"] = serde_json::Value::from(payload.name.clone());
                    value["face"] = serde_json::Value::from(index);
                    value["audit"] = serde_json::Value::from(audit);
                    (payload.name.clone(), index, value.to_string())
                })
            })
            .collect()
    });
    rows.sort();
    let mut file = std::io::BufWriter::new(std::fs::File::create(&out)?);
    for (_, _, line) in &rows {
        writeln!(file, "{line}")?;
    }
    eprintln!("wrote {} faces to {out}", rows.len());
    Ok(())
}
