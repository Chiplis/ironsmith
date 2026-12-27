//! Probe-only: measure every instrumented literal string inspection in
//! ironsmith-text over the registry corpus, then switch each one off in turn
//! on (a sample of) the cards it matched and report which cards' snapshot or
//! audit lines change. Needs the text crate instrumented with
//! instrument_inspect.py + inspect_probe.rs. Reads the status DB only.
//!
//! usage: ablate_inspect --db-path <db> --out <dir> [--cap <cards per site>]
//!        [--skip <tsv of file,line,method,needle to leave on>] [--stats-only]
//! Writes <dir>/stats.tsv (every evaluated site), <dir>/ablate.tsv,
//! <dir>/diffs.jsonl and <dir>/inflight.log (S/E markers to find a crash).
//!
//! --joint <tsv of file,line,method,needle> instead switches the whole listed
//! set off at once on every card, and for each card that changes finds which
//! listed sites must stay on for it to compile as before (sites that only
//! matter together, such as two copies of one check). Writes
//! <dir>/joint_changed.tsv and <dir>/joint_keep.tsv.

use ironsmith_text::inspect_probe;
use ironsmith_tools::{CardStatusDb, compile_authoritative_snapshot_with_audit};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

fn faces(payload: &ironsmith_tools::corpus::CorpusCard) -> Vec<serde_json::Value> {
    payload
        .faces
        .iter()
        .enumerate()
        .map(|(index, face)| {
            let (mut snapshot, audit, _) = compile_authoritative_snapshot_with_audit(face);
            snapshot.compiled_card_definition = None;
            let mut value = serde_json::to_value(&snapshot).expect("snapshot serializes");
            if let Some(map) = value.as_object_mut() {
                map.remove("content_hash");
            }
            value["registry_card"] = serde_json::Value::from(payload.name.clone());
            value["face"] = serde_json::Value::from(index);
            value["audit"] = serde_json::Value::from(audit);
            value
        })
        .collect()
}

fn esc(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (mut db_path, mut out, mut skip_path) = (None, None, None);
    let mut joint_path: Option<String> = None;
    let mut cap = 30usize;
    let mut stats_only = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--db-path" => db_path = args.next(),
            "--out" => out = args.next(),
            "--skip" => skip_path = args.next(),
            "--joint" => joint_path = args.next(),
            "--cap" => cap = args.next().ok_or("--cap n")?.parse()?,
            "--stats-only" => stats_only = true,
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    let db_path = db_path.ok_or("--db-path required")?;
    let out = out.ok_or("--out required")?;
    std::fs::create_dir_all(&out)?;
    let mut skip: HashSet<(String, u32, String, String)> = HashSet::new();
    if let Some(path) = skip_path {
        for line in std::fs::read_to_string(path)?.lines().filter(|l| !l.is_empty()) {
            let cells: Vec<&str> = line.split('\t').collect();
            skip.insert((cells[0].to_string(), cells[1].parse()?, cells[2].to_string(), cells[3].to_string()));
        }
    }

    let db = CardStatusDb::open_read_only(&db_path)?;
    let mut cards = db.registry_corpus_cards()?;
    drop(db);
    cards.sort_by(|a, b| a.name.cmp(&b.name));
    let cards = Arc::new(cards);
    eprintln!("baseline pass over {} cards", cards.len());
    std::panic::set_hook(Box::new(|_| {}));

    let pool = rayon::ThreadPoolBuilder::new().stack_size(64 * 1024 * 1024).build()?;
    let started = Instant::now();
    let base: Vec<Vec<serde_json::Value>> = pool.install(|| {
        cards
            .par_iter()
            .enumerate()
            .map(|(index, payload)| {
                inspect_probe::set_card(Some(index as u32));
                let value = std::panic::catch_unwind(|| faces(payload)).unwrap_or_default();
                inspect_probe::set_card(None);
                value
            })
            .collect()
    });
    eprintln!("baseline done in {:?}", started.elapsed());
    let base = Arc::new(base);

    let stats = inspect_probe::stats();
    {
        let mut file = std::io::BufWriter::new(std::fs::File::create(format!("{out}/stats.tsv"))?);
        writeln!(file, "file\tline\tmethod\tneedle\tcalls\tfires\tcall_cards\talways_cards\tfired_cards")?;
        for ((f, l, m, n), site) in &stats {
            writeln!(
                file,
                "{f}\t{l}\t{m}\t{}\t{}\t{}\t{}\t{}\t{}",
                esc(n), site.calls, site.fires, site.call_cards, site.always_cards, site.fired_cards.len()
            )?;
        }
    }
    eprintln!("{} sites evaluated; wrote stats.tsv", stats.len());
    if stats_only {
        return Ok(());
    }

    if let Some(path) = joint_path {
        let mut set: Vec<(String, u32, String, String)> = Vec::new();
        for line in std::fs::read_to_string(path)?.lines().filter(|l| !l.is_empty()) {
            let cells: Vec<&str> = line.split('\t').collect();
            set.push((cells[0].to_string(), cells[1].parse()?, cells[2].to_string(), cells[3].to_string()));
        }
        // Sites of the set that matched on each card in the baseline pass.
        let listed: HashMap<(&str, u32, &str, String), usize> =
            set.iter().enumerate().map(|(at, s)| ((s.0.as_str(), s.1, s.2.as_str(), s.3.clone()), at)).collect();
        let mut fired_on: HashMap<u32, Vec<usize>> = HashMap::new();
        for ((f, l, m, n), site) in &stats {
            if let Some(at) = listed.get(&(*f, *l, *m, esc(n))) {
                for card in &site.fired_cards {
                    fired_on.entry(*card).or_default().push(*at);
                }
            }
        }
        // The needle column is escaped in the list; compare against raw needles.
        let raw: Vec<(String, u32, String, String)> = set
            .iter()
            .map(|s| (s.0.clone(), s.1, s.2.clone(), s.3.replace("\\n", "\n").replace("\\t", "\t").replace("\\\\", "\\")))
            .collect();
        eprintln!("joint pass: {} sites off on {} cards", raw.len(), fired_on.len());
        let watch: Arc<Mutex<HashMap<u32, Instant>>> = Arc::new(Mutex::new(HashMap::new()));
        {
            let (watch, cards) = (watch.clone(), cards.clone());
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(60));
                for (card, since) in watch.lock().unwrap().iter() {
                    if since.elapsed() > Duration::from_secs(120) {
                        eprintln!("SLOW {} ({:?})", cards[*card as usize].name, since.elapsed());
                    }
                }
            });
        }
        let live = Mutex::new(std::fs::File::create(format!("{out}/joint_live.tsv"))?);
        let mut todo: Vec<(&u32, &Vec<usize>)> = fired_on.iter().collect();
        todo.sort();
        let outcome: Vec<(u32, Vec<usize>, bool)> = pool.install(|| {
            todo.par_iter()
                .filter_map(|(card, fired)| {
                    let card = **card;
                    watch.lock().unwrap().insert(card, Instant::now());
                    let run = |keep: &[usize]| {
                        let off: Vec<_> = fired.iter().filter(|at| !keep.contains(at)).map(|at| raw[*at].clone()).collect();
                        inspect_probe::set_disabled(off);
                        let value = std::panic::catch_unwind(|| faces(&cards[card as usize])).ok();
                        inspect_probe::set_disabled(Vec::new());
                        value.as_ref() == Some(&base[card as usize])
                    };
                    let mut keep: Vec<usize> = Vec::new();
                    let mut resolved = run(&keep);
                    if resolved {
                        watch.lock().unwrap().remove(&card);
                        return None;
                    }
                    // Find one culprit at a time by bisection: the shortest prefix of the
                    // still-off sites whose switching off changes the card ends in a site
                    // that has to stay on.
                    let changes = |off_sites: &[usize]| {
                        let off: Vec<_> = off_sites.iter().map(|at| raw[*at].clone()).collect();
                        inspect_probe::set_disabled(off);
                        let value = std::panic::catch_unwind(|| faces(&cards[card as usize])).ok();
                        inspect_probe::set_disabled(Vec::new());
                        value.as_ref() != Some(&base[card as usize])
                    };
                    while !resolved && keep.len() < fired.len() && keep.len() < 12 {
                        let rest: Vec<usize> = fired.iter().copied().filter(|at| !keep.contains(at)).collect();
                        let (mut lo, mut hi) = (0usize, rest.len());
                        while lo + 1 < hi {
                            let mid = (lo + hi) / 2;
                            if changes(&rest[..mid]) { hi = mid } else { lo = mid }
                        }
                        keep.push(rest[hi - 1]);
                        resolved = run(&keep);
                    }
                    {
                        let names: Vec<String> = keep.iter().map(|at| format!("{}:{}:{}", set[*at].0, set[*at].1, set[*at].2)).collect();
                        let mut live = live.lock().unwrap();
                        let _ = writeln!(live, "{}\t{resolved}\t{}", cards[card as usize].name, names.join(" | "));
                        let _ = live.flush();
                    }
                    watch.lock().unwrap().remove(&card);
                    Some((card, keep, resolved))
                })
                .collect()
        });
        let mut keep_all: HashMap<usize, Vec<u32>> = HashMap::new();
        let mut file = std::io::BufWriter::new(std::fs::File::create(format!("{out}/joint_changed.tsv"))?);
        writeln!(file, "card\tresolved\tkept_sites")?;
        for (card, keep, resolved) in &outcome {
            let names: Vec<String> = keep.iter().map(|at| format!("{}:{}:{}", set[*at].0, set[*at].1, set[*at].2)).collect();
            writeln!(file, "{}\t{resolved}\t{}", cards[*card as usize].name, names.join(" | "))?;
            for at in keep {
                keep_all.entry(*at).or_default().push(*card);
            }
        }
        drop(file);
        let mut file = std::io::BufWriter::new(std::fs::File::create(format!("{out}/joint_keep.tsv"))?);
        let mut kept: Vec<_> = keep_all.into_iter().collect();
        kept.sort();
        for (at, on) in &kept {
            let s = &set[*at];
            writeln!(file, "{}\t{}\t{}\t{}\t{}\t{}", s.0, s.1, s.2, s.3, on.len(), cards[on[0] as usize].name)?;
        }
        drop(file);
        eprintln!("joint: {} cards changed, {} sites must stay; done in {:?}", outcome.len(), kept.len(), started.elapsed());
        std::process::exit(0);
    }

    // (unit index, card index); at most `cap` evenly spaced fired cards a site.
    let units: Vec<(String, u32, String, String)> = stats
        .iter()
        .map(|((f, l, m, n), _)| (f.to_string(), *l, m.to_string(), n.to_string()))
        .collect();
    let mut work: Vec<(usize, u32)> = Vec::new();
    let mut tested = vec![0usize; units.len()];
    for (index, (_, site)) in stats.iter().enumerate() {
        if skip.contains(&units[index]) {
            continue;
        }
        let mut fired = site.fired_cards.clone();
        fired.sort_unstable();
        let step = (fired.len() as f64 / cap as f64).max(1.0);
        let mut at = 0.0f64;
        while (at as usize) < fired.len() && tested[index] < cap {
            work.push((index, fired[at as usize]));
            tested[index] += 1;
            at += step;
        }
    }
    eprintln!("{} units, {} unit-card recompiles", units.len(), work.len());

    let units = Arc::new(units);
    let inflight: Arc<Mutex<HashMap<(usize, u32), Instant>>> = Arc::new(Mutex::new(HashMap::new()));
    let log = Arc::new(Mutex::new(std::fs::File::create(format!("{out}/inflight.log"))?));
    // result: 0 same, 1 changed, 2 panicked
    let (tx, rx) = mpsc::channel::<(usize, u32, u8, Option<Vec<serde_json::Value>>)>();
    let total = work.len();
    for (index, card) in work {
        let (tx, units, cards, base, inflight, log) =
            (tx.clone(), units.clone(), cards.clone(), base.clone(), inflight.clone(), log.clone());
        pool.spawn(move || {
            inflight.lock().unwrap().insert((index, card), Instant::now());
            {
                let mut log = log.lock().unwrap();
                let _ = writeln!(log, "S {index} {card}");
            }
            inspect_probe::set_disabled(vec![units[index].clone()]);
            let value = std::panic::catch_unwind(|| faces(&cards[card as usize]));
            inspect_probe::set_disabled(Vec::new());
            inflight.lock().unwrap().remove(&(index, card));
            {
                let mut log = log.lock().unwrap();
                let _ = writeln!(log, "E {index} {card}");
            }
            let message = match value {
                Err(_) => (index, card, 2, None),
                Ok(value) if value == base[card as usize] => (index, card, 0, None),
                Ok(value) => (index, card, 1, Some(value)),
            };
            let _ = tx.send(message);
        });
    }
    drop(tx);

    let mut results: Vec<(usize, u32, u8, Option<Vec<serde_json::Value>>)> = Vec::with_capacity(total);
    let mut hung: HashSet<(usize, u32)> = HashSet::new();
    let mut last_report = Instant::now();
    while results.len() + hung.len() < total {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(message) => results.push(message),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if last_report.elapsed() > Duration::from_secs(30) {
            last_report = Instant::now();
            for (key, since) in inflight.lock().unwrap().iter() {
                if since.elapsed() > Duration::from_secs(120) && hung.insert(*key) {
                    eprintln!("HUNG {:?} on {}", units[key.0], cards[key.1 as usize].name);
                }
            }
            eprintln!("{}/{} done, {} hung, {:?}", results.len(), total, hung.len(), started.elapsed());
            if hung.len() >= pool.current_num_threads() {
                eprintln!("every worker is hung; writing partial results");
                break;
            }
        }
    }

    let mut changed: Vec<Vec<u32>> = vec![Vec::new(); units.len()];
    let mut panicked: Vec<Vec<u32>> = vec![Vec::new(); units.len()];
    let mut hung_by: Vec<usize> = vec![0; units.len()];
    for (index, card, kind, _) in &results {
        match kind {
            1 => changed[*index].push(*card),
            2 => panicked[*index].push(*card),
            _ => {}
        }
    }
    for (index, _) in &hung {
        hung_by[*index] += 1;
    }
    let mut file = std::io::BufWriter::new(std::fs::File::create(format!("{out}/ablate.tsv"))?);
    writeln!(file, "file\tline\tmethod\tneedle\tcalls\tfires\tcall_cards\talways_cards\tfired_cards\ttested\tchanged\tpanicked\thung\tskipped\tsample")?;
    for (index, ((f, l, m, n), site)) in stats.iter().enumerate() {
        changed[index].sort_unstable();
        let sample = changed[index]
            .iter()
            .chain(panicked[index].iter())
            .take(8)
            .map(|card| cards[*card as usize].name.as_str())
            .collect::<Vec<_>>()
            .join(" | ");
        writeln!(
            file,
            "{f}\t{l}\t{m}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{sample}",
            esc(n), site.calls, site.fires, site.call_cards, site.always_cards, site.fired_cards.len(),
            tested[index], changed[index].len(), panicked[index].len(), hung_by[index],
            u8::from(skip.contains(&units[index]))
        )?;
    }
    drop(file);
    let mut file = std::io::BufWriter::new(std::fs::File::create(format!("{out}/diffs.jsonl"))?);
    let mut written: HashMap<usize, usize> = HashMap::new();
    results.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    for (index, card, kind, value) in &results {
        let (1, Some(value)) = (kind, value) else { continue };
        let count = written.entry(*index).or_default();
        if *count >= 3 {
            continue;
        }
        *count += 1;
        let unit = &units[*index];
        let row = serde_json::json!({
            "site": format!("{}:{}", unit.0, unit.1), "method": unit.2, "needle": unit.3,
            "card": cards[*card as usize].name,
            "base": base[*card as usize], "cand": value,
        });
        writeln!(file, "{row}")?;
    }
    drop(file);
    eprintln!("done in {:?}", started.elapsed());
    std::process::exit(0);
}
