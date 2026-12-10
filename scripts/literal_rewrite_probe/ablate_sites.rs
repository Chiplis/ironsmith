//! Ablation-only: for each listed literal rewrite site, recompile exactly the
//! cards it fires on with that one site switched off, and report which cards'
//! authoritative snapshot (coverage, compiled text, scores) or audit lines
//! change. Needs the text crate instrumented with ablate_probe.rs. Reads the
//! status DB; writes nothing to it.
//!
//! usage: ablate_sites --db-path <db> --sites <tsv: file, line, needle[, group]> --out <tsv>
//!        --diffs <jsonl> [--base <jsonl>]
//! --base writes the uninstrumented-equivalent baseline pass (same format as
//! dump_text_surfaces) so it can be checked against a real dump. --fired-out
//! writes every instrumented site's full fired card set as JSON.

use ironsmith_text::replace_probe;
use ironsmith_tools::{CardStatusDb, compile_authoritative_snapshot_with_audit};
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::Write;

fn faces(payload: &ironsmith_tools::corpus::CorpusCard) -> Vec<serde_json::Value> {
    payload
        .faces
        .iter()
        .enumerate()
        .map(|(index, face)| {
            let (mut snapshot, audit, _) = compile_authoritative_snapshot_with_audit(face);
            snapshot.compiled_card_definition = None;
            let mut value = serde_json::to_value(&snapshot).expect("snapshot serializes");
            value["registry_card"] = serde_json::Value::from(payload.name.clone());
            value["face"] = serde_json::Value::from(index);
            value["audit"] = serde_json::Value::from(audit);
            value
        })
        .collect()
}

fn comparable(mut value: serde_json::Value) -> serde_json::Value {
    if let Some(map) = value.as_object_mut() {
        map.remove("content_hash");
    }
    value
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (mut db_path, mut sites_path, mut out, mut diffs, mut base_out, mut fired_out) = (None, None, None, None, None, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--db-path" => db_path = args.next(),
            "--sites" => sites_path = args.next(),
            "--out" => out = args.next(),
            "--diffs" => diffs = args.next(),
            "--base" => base_out = args.next(),
            "--fired-out" => fired_out = args.next(),
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    let db_path = db_path.ok_or("--db-path required")?;
    let sites_path = sites_path.ok_or("--sites required")?;
    let out = out.ok_or("--out required")?;
    let diffs = diffs.ok_or("--diffs required")?;

    // One ablation unit per row; rows sharing a non-empty `group` value are
    // switched off together as one unit (to test deletions jointly).
    let tsv = std::fs::read_to_string(&sites_path)?;
    let mut lines = tsv.lines();
    let header: Vec<&str> = lines.next().ok_or("empty sites")?.split('\t').collect();
    let col = |name: &str| header.iter().position(|h| *h == name).ok_or(format!("no {name} column"));
    let (file_col, line_col, needle_col) = (col("file")?, col("line")?, col("needle")?);
    let group_col = col("group").ok();
    let mut units: Vec<(String, Vec<(String, u32, String)>)> = Vec::new();
    for l in lines.filter(|l| !l.is_empty()) {
        let cells: Vec<&str> = l.split('\t').collect();
        let site = (
            cells[file_col].to_string(),
            cells[line_col].parse::<u32>().expect("line number"),
            cells[needle_col].replace("\\n", "\n"),
        );
        let group = group_col.map(|c| cells[c].to_string()).filter(|g| !g.is_empty());
        match group.and_then(|g| units.iter().position(|(name, _)| *name == g).map(|at| (g, at))) {
            Some((_, at)) => units[at].1.push(site),
            None => {
                let name = group_col
                    .map(|c| cells[c].to_string())
                    .filter(|g| !g.is_empty())
                    .unwrap_or_else(|| format!("{}:{}", site.0, site.1));
                units.push((name, vec![site]));
            }
        }
    }

    let db = CardStatusDb::open_read_only(&db_path)?;
    let cards = db.registry_corpus_cards()?;
    drop(db);
    let by_name: HashMap<&str, &ironsmith_tools::corpus::CorpusCard> =
        cards.iter().map(|card| (card.name.as_str(), card)).collect();
    eprintln!("baseline pass over {} cards", cards.len());

    let pool = rayon::ThreadPoolBuilder::new().stack_size(64 * 1024 * 1024).build()?;
    let base: HashMap<String, Vec<serde_json::Value>> = pool.install(|| {
        cards
            .par_iter()
            .map(|payload| {
                replace_probe::set_card(Some(payload.name.clone()));
                let value = faces(payload);
                replace_probe::set_card(None);
                (payload.name.clone(), value)
            })
            .collect()
    });
    if let Some(base_out) = base_out {
        let mut rows: Vec<(&String, String)> = base
            .iter()
            .flat_map(|(name, faces)| faces.iter().map(move |face| (name, face.to_string())))
            .collect();
        rows.sort();
        let mut file = std::io::BufWriter::new(std::fs::File::create(&base_out)?);
        for (_, row) in rows {
            writeln!(file, "{row}")?;
        }
    }

    if let Some(fired_out) = fired_out {
        let rows: Vec<serde_json::Value> = replace_probe::fired_all()
            .into_iter()
            .map(|(file, line, needle, cards)| serde_json::json!({"file": file, "line": line, "needle": needle, "cards": cards}))
            .collect();
        std::fs::write(&fired_out, serde_json::to_string(&rows)?)?;
    }

    let work: Vec<(usize, String)> = units
        .iter()
        .enumerate()
        .flat_map(|(index, (_, sites))| {
            let cards: std::collections::BTreeSet<String> = sites
                .iter()
                .flat_map(|(file, line, needle)| replace_probe::fired(file, *line, needle))
                .collect();
            cards.into_iter().map(move |card| (index, card))
        })
        .collect();
    eprintln!("{} units, {} unit-card recompiles", units.len(), work.len());

    let changed: Vec<(usize, String, Vec<serde_json::Value>)> = pool.install(|| {
        work.par_iter()
            .filter_map(|(index, card)| {
                replace_probe::set_disabled(units[*index].1.clone());
                let value = faces(by_name[card.as_str()]);
                replace_probe::set_disabled(Vec::new());
                let base_faces = &base[card];
                let same = value.len() == base_faces.len()
                    && value.iter().zip(base_faces).all(|(a, b)| comparable(a.clone()) == comparable(b.clone()));
                (!same).then(|| (*index, card.clone(), value))
            })
            .collect()
    });

    let mut per_unit: Vec<Vec<&str>> = vec![Vec::new(); units.len()];
    for (index, card, _) in &changed {
        per_unit[*index].push(card);
    }
    let mut file = std::io::BufWriter::new(std::fs::File::create(&out)?);
    writeln!(file, "unit\tfile\tline\tneedle\tsites\tfired_cards\tchanged_cards\tsample")?;
    for (index, (name, sites)) in units.iter().enumerate() {
        let fired = work.iter().filter(|(unit, _)| *unit == index).count();
        let mut changed_cards = per_unit[index].clone();
        changed_cards.sort();
        let (site_file, line, needle) = &sites[0];
        writeln!(
            file,
            "{name}\t{site_file}\t{line}\t{}\t{}\t{fired}\t{}\t{}",
            needle.replace('\n', "\\n"),
            sites.len(),
            changed_cards.len(),
            changed_cards.iter().take(12).copied().collect::<Vec<_>>().join(" | ")
        )?;
    }
    let mut file = std::io::BufWriter::new(std::fs::File::create(&diffs)?);
    let mut written: HashMap<usize, usize> = HashMap::new();
    let mut ordered = changed.iter().collect::<Vec<_>>();
    ordered.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    for (index, card, value) in ordered {
        let count = written.entry(*index).or_default();
        if *count >= 5 {
            continue;
        }
        *count += 1;
        let row = serde_json::json!({
            "unit": units[*index].0, "card": card,
            "base": base[card], "cand": value,
        });
        writeln!(file, "{row}")?;
    }
    eprintln!("{} changed unit-card pairs; wrote {out} and {diffs}", changed.len());
    Ok(())
}
