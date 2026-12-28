//! Exercise the session's actual Commander pairing predicate on catalog cards.
//! The planner supplies both expected partners and incompatible alternatives.
use super::{CardDefinition, WasmGame};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, BufWriter, Write},
    path::Path,
};

fn load(root: &Path, route: &str) -> CardDefinition {
    assert!(
        route
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    );
    let bytes = fs::read(
        root.join("web/ui/public/cards")
            .join(format!("{route}.json")),
    )
    .unwrap();
    let mut artifact: Value = serde_json::from_slice(&bytes).unwrap();
    ironsmith_runtime_catalog::artifact_materializer::materialize_definition(
        serde_json::from_value(artifact["artifacts"][0]["payload"]["definition"].take()).unwrap(),
    )
    .unwrap()
}

// Inspect the opening shuffle before drawing a hand. Physical identities make
// the permutation observable even with 98 copies of the same basic land.
fn setup(
    session: &mut WasmGame,
    a: &CardDefinition,
    b: &CardDefinition,
    size: usize,
) -> Result<(), String> {
    session.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 40, 73);
    session.match_format = if size == 60 {
        super::MatchFormatInput::CommanderDraft
    } else {
        super::MatchFormatInput::Commander
    };
    session.registry.register(a.clone());
    session.registry.register(b.clone());
    let names = vec![a.card.name.to_string(), b.card.name.to_string()];
    session.populate_explicit_libraries(&[
        vec!["Wastes".into(); size - 2],
        vec!["Wastes".into(); size - 2],
    ])?;
    session.populate_explicit_commanders(&[names.clone(), names.clone()])?;
    let before: Vec<_> = session
        .game
        .players
        .iter()
        .map(|p| p.library.iter().copied().collect::<Vec<_>>())
        .collect();
    session.finish_match_setup(0)?;
    for (p, order) in session.game.players.iter().zip(before) {
        if p.starting_deck_size != Some(size as u32)
            || p.commanders.len() != 2
            || p.library.len() != size - 2
        {
            return Err(format!(
                "wrong starting deck, commanders, or library for {size}"
            ));
        }
        for name in &names {
            if !p.commanders.iter().any(|&id| {
                session.game.object(id).is_some_and(|o| {
                    o.name.as_str() == name.as_str()
                        && o.zone == ironsmith::Zone::Command
                        && o.owner == p.id
                }) && session.game.is_commander(id)
            }) {
                return Err(format!("missing {name} from command zone"));
            }
        }
        if p.library.iter().copied().eq(order.iter().copied())
            || order.iter().any(|id| !p.library.iter().any(|x| x == id))
        {
            return Err(format!(
                "expected permutation of {} library cards",
                size - 2
            ));
        }
    }
    Ok(())
}

#[test]
#[ignore = "Generate output/rulings-partners-deck/plan.jsonl with scripts/ruling_families/partners.py"]
fn partners_deck_corpus() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = root.join("output/rulings-partners-deck");
    let mut cards = HashMap::new();
    let mut out = BufWriter::new(fs::File::create(dir.join("ledger.tmp")).unwrap());
    let mut session = WasmGame::new();
    session.registry.register(load(&root, "wastes"));
    let mut rows = 0;
    let mut failures = 0;
    for line in BufReader::new(fs::File::open(dir.join("plan.jsonl")).unwrap()).lines() {
        let mut row: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let mut issues = Vec::new();
        for pair in row["pairs"].as_array().unwrap() {
            let mut defs = Vec::new();
            for spec in [&row["subject"], &pair["other"]] {
                let route = spec["route"].as_str().unwrap();
                let def = cards
                    .entry(route.to_owned())
                    .or_insert_with(|| load(&root, route));
                assert_eq!(def.card.name, spec["name"].as_str().unwrap());
                defs.push(def.clone());
            }
            let expected = pair["legal"].as_bool().unwrap();
            if expected && row["scenario"].as_str().unwrap().starts_with("setup") {
                for size in [100, 60] {
                    if size == 100 || row["scenario"] == "setup-draft" {
                        if let Err(msg) = setup(&mut session, &defs[0], &defs[1], size) {
                            issues.push(msg);
                        }
                    }
                }
            }
            for (a, b) in [(&defs[0], &defs[1]), (&defs[1], &defs[0])] {
                if WasmGame::commander_pair_is_legal(a, b) != expected {
                    issues.push(format!(
                        "{} with {} expected legal={expected}",
                        a.card.name, b.card.name
                    ));
                }
            }
        }
        if row["pairs"].as_array().unwrap().is_empty() {
            let def = load(&root, row["subject"]["route"].as_str().unwrap());
            assert_eq!(def.card.name, row["subject"]["name"].as_str().unwrap());
            session.registry.register(def.clone());
            if let Err(message) =
                deck_rule(&root, &mut session, &def, row["scenario"].as_str().unwrap())
            {
                issues.push(message);
            }
        } else {
            assert!(row["pairs"].as_array().unwrap().len() >= 2);
        }
        let status = if issues.is_empty() {
            "passed"
        } else {
            failures += 1;
            "failed"
        };
        let scenario = row["scenario"].take();
        row["checks"] = json!([{"family":"partners_deck","scenario":scenario,"status":status,"diagnostic":issues.join(", ")}]);
        row["status"] = json!(status);
        for key in ["subject", "pairs", "scenario"] {
            row.as_object_mut().unwrap().remove(key);
        }
        writeln!(out, "{row}").unwrap();
        rows += 1;
    }
    assert!(rows > 0);
    out.flush().unwrap();
    fs::rename(dir.join("ledger.tmp"), dir.join("ledger.jsonl")).unwrap();
    println!("Commander pair corpus: {rows} rulings, {failures} failed");
    assert_eq!(failures, 0, "see output/rulings-partners-deck/ledger.jsonl");
}

fn deck_rule(root: &Path, s: &mut WasmGame, d: &CardDefinition, rule: &str) -> Result<(), String> {
    use super::ColorSet;
    let control = load(root, "grizzly-bears");
    s.registry.register(control.clone());
    match rule {
        "two-background-roles" => {
            assert_eq!(d.card.name, "Faceless One");
            let creature = load(root, "wilson-refined-grizzly");
            let background = load(root, "acolyte-of-bahamut");
            let ordinary = load(root, "isamaru-hound-of-konda");
            for (other, expected) in [(&creature, true), (&background, true), (&ordinary, false)] {
                for (a, b) in [(d, other), (other, d)] {
                    if WasmGame::commander_pair_is_legal(a, b) != expected {
                        return Err(format!(
                            "{} with {} expected legal={expected}",
                            a.card.name, b.card.name
                        ));
                    }
                }
            }
            // A legal pair in either direction cannot be extended with a third commander.
            let names = [d, &creature, &background]
                .map(|x| x.card.name.to_string())
                .to_vec();
            let deck = vec!["Wastes".to_string(); 97];
            match s.validate_commander_setup(
                super::MatchFormatInput::Commander,
                2,
                &[deck.clone(), deck],
                &[names.clone(), names],
                None,
                &[],
            ) {
                Err(problem) if problem.contains("1 or 2 commanders") => {}
                other => {
                    return Err(format!(
                        "expected three commanders to fail the count check, got {other:?}"
                    ));
                }
            }
        }
        "basic-copies" => {
            assert!(d.card.name == "Wastes" || d.card.name == "Snow-Covered Wastes");
            s.validate_normal_constructed_definitions([d; 60])?;
            if s.validate_normal_constructed_definitions([&control; 5])
                .is_ok()
            {
                return Err("ordinary fifth copy accepted".into());
            }
            let mut counts = HashMap::new();
            for _ in 0..99 {
                s.count_singleton_format_card(d, &mut counts, "Commander")?;
            }
        }
        "format-legality" => {
            assert!(matches!(
                d.card.name.as_str(),
                "Templar Knight" | "Shadowborn Apostle"
            ));
            s.validate_normal_constructed_definitions([d; 5])?;
            if s.validate_normal_constructed_definitions([&control; 5])
                .is_ok()
            {
                return Err("ordinary fifth copy accepted".into());
            }
            // The session validates copies. The public lobby separately validates
            // format legality. Run its actual validator against the shipped catalog.
            let probe=std::process::Command::new("node")
                .current_dir(root).args(["--input-type=module","--eval",r#"
import { validateFormatDeck } from './web/ui/src/lib/relay/format-legality.js';
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
const catalog = JSON.parse(readFileSync('./web/ui/src/lib/relay/format-catalog.generated.json','utf8'));
const name = process.argv[1];
for(const format of ['modern','standard','pioneer']) {
  const legal = format==="modern" || (format==="pioneer" && name==="Shadowborn Apostle");
  for(const n of [0,1,5]) {
    const deck=[...Array(60-n).fill('Plains'),...Array(n).fill(name)];
    const report=validateFormatDeck(format,deck,[],[],catalog);
    assert.equal(report.ready,legal || n===0,format);
    if (legal || n===0) assert.deepEqual(report.errors,[],format);
    else assert.match(report.cardProblems[name], /not legal/i);
  }
}
"#, d.card.name.as_str()]).output().map_err(|e|format!("Node format probe unavailable: {e}"))?;
            if !probe.status.success() {
                return Err(String::from_utf8_lossy(&probe.stderr).into_owned());
            }
        }
        "legendary-copies" => {
            let other = load(root, "god-eternal-oketra");
            s.registry.register(other.clone());
            s.validate_normal_constructed_definitions([
                d, d, d, d, &other, &other, &other, &other,
            ])?;
            if s.validate_normal_constructed_definitions([d; 5]).is_ok() {
                return Err("accepted a fifth copy in normal constructed".into());
            }
        }
        "singleton" => {
            let mut counts = HashMap::new();
            s.count_singleton_format_card(&control, &mut counts, "Commander")?;
            if s.count_singleton_format_card(&control, &mut counts, "Commander")
                .is_ok()
            {
                return Err("accepted duplicate Grizzly Bears".into());
            }
            let limited = d.card.name == "Nazgûl";
            for _ in 0..if limited { 9 } else { 50 } {
                s.count_singleton_format_card(d, &mut counts, "Commander")?;
            }
            if limited
                && s.count_singleton_format_card(d, &mut counts, "Commander")
                    .is_ok()
            {
                return Err("accepted tenth Nazgûl".into());
            }
        }
        "eligibility" => {
            if WasmGame::is_ordinary_commander_eligible(&control)
                || !WasmGame::is_ordinary_commander_eligible(d)
            {
                return Err("expected only Grist to be eligible".into());
            }
        }
        "white-identity" => {
            let identity = s.commander_definition_color_identity(d)?;
            if identity != ColorSet::WHITE {
                return Err(format!("expected white, got {identity:?}"));
            }
            s.validate_commander_card_identity(&load(root, "plains"), identity)?;
            if s.validate_commander_card_identity(&load(root, "dark-ritual"), identity)
                .is_ok()
            {
                return Err("accepted black spell".into());
            }
        }
        "green-identity" => {
            if s.commander_definition_color_identity(d)? != ColorSet::GREEN {
                return Err("expected green".into());
            }
            for id in [ColorSet::GREEN, ColorSet::GREEN.union(ColorSet::RED)] {
                s.validate_commander_card_identity(d, id)?;
            }
            if s.validate_commander_card_identity(d, ColorSet::RED).is_ok() {
                return Err("accepted with red commander".into());
            }
        }
        _ => panic!("unknown deck scenario {rule}"),
    }
    Ok(())
}
