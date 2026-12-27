//! Data-driven checks for scripts/rulings_corpus.py
#[path = "../rulings/support.rs"]
#[allow(dead_code, unused_imports)]
mod support;
use serde_json::{Value as Json, json};
use std::{
    fs,
    io::{self, BufRead},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};
use support::*;
const FIXTURES: &str = "";
#[allow(dead_code)]
struct Case {
    id: usize,
    scenario: String,
    name: String,
    comment: String,
    def: CardDefinition,
    faces: Vec<CardDefinition>,
}
fn subject(job: &Json) -> Vec<CardDefinition> {
    let route = job["route"].as_str().expect("missing card route");
    assert!(route.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/ui/public/cards")
        .join(format!("{route}.json"));
    let mut data: Json = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let mut defs: Vec<_> = data["artifacts"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .map(|a| {
            ironsmith_runtime_catalog::artifact_materializer::materialize_definition(
                serde_json::from_value(a["payload"]["definition"].take()).unwrap(),
            )
            .unwrap()
        })
        .collect();
    let ids: std::collections::HashMap<_, _> =
        defs.iter().map(|d| (d.card.id, CardId::new())).collect();
    for d in &mut defs {
        d.card.id = ids[&d.card.id];
        d.card.other_face = d.card.other_face.map(|other| ids[&other]);
    }
    let names: Vec<_> = defs.iter().map(|x| x.card.name.as_str()).collect();
    assert_eq!(
        names,
        job["faces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap())
            .collect::<Vec<_>>(),
        "card mismatch"
    );
    defs
}
fn panic_text(e: Box<dyn std::any::Any + Send>) -> String {
    e.downcast_ref::<String>()
        .cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_else(|| "unknown panic".into())
}
fn execute(job: Json) {
    let faces = catch_unwind(AssertUnwindSafe(|| subject(&job))).map_err(panic_text);
    for row in job["cases"].as_array().unwrap() {
        let (status, diagnostic) = match &faces {
            Err(msg) => ("fixture_error", msg.clone()),
            Ok(defs) => {
                let c = Case {
                    id: row["id"].as_u64().unwrap() as usize,
                    scenario: row["scenario"].as_str().unwrap().into(),
                    name: job["name"].as_str().unwrap().into(),
                    comment: row["comment"].as_str().unwrap().into(),
                    def: defs[0].clone(),
                    faces: defs.clone(),
                };
                match catch_unwind(AssertUnwindSafe(|| {
                    dispatch(row["family"].as_str().unwrap(), &c)
                })) {
                    Ok(()) => ("passed", String::new()),
                    Err(e) => ("failed", panic_text(e)),
                }
            }
        };
        println!(
            "RULING_RESULT {}",
            json!({"id":row["id"],"family":row["family"],"scenario":row["scenario"],"status":status,"diagnostic":diagnostic})
        );
    }
}
#[test]
#[ignore = "Run via python3 scripts/rulings_corpus.py with a local snapshot"]
fn run_corpus() {
    let f = fs::File::open(std::env::var("RULINGS_PLAN").unwrap()).unwrap();
    let lines = std::sync::Mutex::new(io::BufReader::new(f).lines());
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().unwrap().get().min(6) {
            s.spawn(|| {
                loop {
                    let Some(line) = lines.lock().unwrap().next() else {
                        break;
                    };
                    execute(serde_json::from_str(&line.unwrap()).unwrap());
                }
            });
        }
    });
}

// Family registry
mod adventure;
mod color;
mod combat;
mod commander;
mod convoke;
mod energy;
mod facedown;
mod flashback;
mod freecast;
mod kicker;
mod landfall;
mod lifegain;
mod manavalue;
mod totalcost;
mod typings;
fn dispatch(family: &str, c: &Case) {
    match family {
        "adventure" => adventure::run(c),
        "color" => color::run(c),
        "combat" => combat::run(c),
        "commander" => commander::run(c),
        "convoke" => convoke::run(c),
        "energy" => energy::run(c),
        "facedown" => facedown::run(c),
        "flashback" => flashback::run(c),
        "freecast" => freecast::run(c),
        "kicker" => kicker::run(c),
        "landfall" => landfall::run(c),
        "lifegain" => lifegain::run(c),
        "manavalue" => manavalue::run(c),
        "totalcost" => totalcost::run(c),
        "typings" => typings::run(c),
        _ => panic!("Unknown family {family}"),
    }
}
