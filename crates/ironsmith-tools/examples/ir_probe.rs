//! Prototype harness for the "model emits IR directly" fallback.
//!
//!   ir_probe dump <name> < oracle-text   -> wire IR JSON of the compiled card
//!   ir_probe load < wire-ir.json         -> materialize, render, round-trip check
//!   ir_probe dump-batch < names.txt     -> one JSON line per card: {name, parse_input, ir | error}
//!   ir_probe compile-batch < rows.jsonl  -> {id, name, text} per line compiled to {id, ir | error}
//!   ir_probe load-batch < irs.jsonl     -> per {id, ir} line: {id, stage, error | text, audit, ir}
//!   ir_probe behave < wire-ir.json       -> resolve the spell, report which cards become playable
use std::io::Read;

use ironsmith::artifact_materializer::{encode_runtime_definition, materialize_definition};
use ironsmith::compiled_text::{compiled_text_lines, semantic_audit_lines};

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).map_err(|e| e.to_string())?;
    match args.first().map(String::as_str) {
        Some("dump") => {
            let name = args.get(1).map(String::as_str).unwrap_or("Probe");
            let definition =
                ironsmith_tools::parse_card_definition_with_runtime_builder(name, input, false)
                    .map_err(|e| format!("compile failed: {e:?}"))?;
            let wire = encode_runtime_definition(definition).map_err(|e| e.to_string())?;
            println!("{}", serde_json::to_string_pretty(&wire).map_err(|e| e.to_string())?);
        }
        Some("load") => {
            let value: serde_json::Value =
                serde_json::from_str(&input).map_err(|e| format!("G0 not JSON: {e}"))?;
            let wire = serde_json::from_value(value.clone())
                .map_err(|e| format!("G1 schema rejected: {e}"))?;
            let definition =
                materialize_definition(wire).map_err(|e| format!("G2 materialize failed: {e:?}"))?;
            println!("G1 schema: ok\nG2 materialize: ok");
            println!("Compiled oracle text:\n{}", compiled_text_lines(&definition).join("\n"));
            println!("Semantic audit text:\n{}", semantic_audit_lines(&definition).join("\n"));
            let again = encode_runtime_definition(definition).map_err(|e| e.to_string())?;
            let again = serde_json::to_value(&again).map_err(|e| e.to_string())?;
            println!(
                "G3 round-trip: {}",
                if again == value { "identical" } else { "differs (defaults filled or fields dropped)" }
            );
            if again != value {
                println!("ROUNDTRIP_JSON:{}", serde_json::to_string(&again).map_err(|e| e.to_string())?);
            }
        }
        Some("dump-batch") => {
            let names: Vec<String> =
                input.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
            let cards = ironsmith_tools::default_cards_path().display().to_string();
            let payloads = ironsmith_tools::load_card_payloads_by_names(&cards, &names)
                .map_err(|e| e.to_string())?;
            for (name, faces) in payloads {
                let Some(payload) = faces.first() else { continue };
                let line = match ironsmith_tools::compile_runtime_definition_from_payload(payload)
                    .and_then(|d| encode_runtime_definition(d).map_err(|e| e.to_string()))
                    .and_then(|w| serde_json::to_value(&w).map_err(|e| e.to_string()))
                {
                    Ok(ir) => serde_json::json!({"name": name, "parse_input": payload.parse_input, "ir": ir}),
                    Err(error) => serde_json::json!({"name": name, "parse_input": payload.parse_input, "error": error}),
                };
                println!("{line}");
            }
        }
        Some("compile-batch") => {
            // {"id", "name", "text"} per line -> {"id", "ir" | "error"}: the real compiler on arbitrary text.
            for line in input.lines().filter(|l| !l.trim().is_empty()) {
                let row: serde_json::Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
                let id = row["id"].clone();
                let name = row["name"].as_str().unwrap_or("Probe").to_string();
                let text = row["text"].as_str().unwrap_or("").to_string();
                let outcome = std::panic::catch_unwind(move || -> Result<serde_json::Value, String> {
                    let definition =
                        ironsmith_tools::parse_card_definition_with_runtime_builder(&name, text, false)
                            .map_err(|e| format!("compile failed: {e:?}"))?;
                    let wire = encode_runtime_definition(definition).map_err(|e| e.to_string())?;
                    serde_json::to_value(&wire).map_err(|e| e.to_string())
                });
                let out = match outcome {
                    Ok(Ok(ir)) => serde_json::json!({"id": id, "ir": ir}),
                    Ok(Err(error)) => serde_json::json!({"id": id, "error": error}),
                    Err(_) => serde_json::json!({"id": id, "error": "compiler panicked"}),
                };
                println!("{out}");
            }
        }
        Some("load-batch") => {
            for line in input.lines().filter(|l| !l.trim().is_empty()) {
                let row: serde_json::Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
                let id = row["id"].clone();
                let ir = row["ir"].clone();
                // A malformed definition may panic inside the engine; report it as a failed stage.
                let outcome = std::panic::catch_unwind(move || -> Result<serde_json::Value, (String, String)> {
                    let probe_ir = ir.clone();
                    let wire = serde_json::from_value(ir).map_err(|e| ("schema".to_string(), e.to_string()))?;
                    let definition = materialize_definition(wire).map_err(|e| {
                        // The engine reports an undecodable payload as an unregistered kind;
                        // decode each effect payload directly to recover the real reason.
                        let mut reasons = Vec::new();
                        effect_decode_errors(&probe_ir, &mut reasons);
                        let detail = if reasons.is_empty() { String::new() } else { format!(" | payload errors: {}", reasons.join(" ; ")) };
                        ("materialize".to_string(), format!("{e:?}{detail}"))
                    })?;
                    let text = compiled_text_lines(&definition).join("\n");
                    let audit = semantic_audit_lines(&definition).join("\n");
                    let again = encode_runtime_definition(definition)
                        .map_err(|e| ("encode".to_string(), e.to_string()))?;
                    let again = serde_json::to_value(&again).map_err(|e| ("encode".to_string(), e.to_string()))?;
                    Ok(serde_json::json!({"stage": "ok", "text": text, "audit": audit, "ir": again}))
                });
                let mut out = match outcome {
                    Ok(Ok(value)) => value,
                    Ok(Err((stage, error))) => serde_json::json!({"stage": stage, "error": error}),
                    Err(_) => serde_json::json!({"stage": "panic", "error": "engine panicked"}),
                };
                out["id"] = id;
                println!("{out}");
            }
        }
        Some("behave") => behave(&input)?,
        _ => return Err("usage: ir_probe dump <name> | load | behave".into()),
    }
    Ok(())
}

/// Every `{"kind": "...", "payload": ...}` node is an effect; collect the ones whose payload
/// does not decode as that kind, innermost first.
fn effect_decode_errors(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for child in map.values() {
                effect_decode_errors(child, out);
            }
            if let (Some(serde_json::Value::String(kind)), Some(payload)) = (map.get("kind"), map.get("payload")) {
                let (kind, payload) = (kind.clone(), payload.clone());
                let decoded = std::panic::catch_unwind(move || {
                    ironsmith_artifact_effect_decoder::decode(&kind, payload).map(|_| ()).map_err(|e| format!("{kind}: {e}"))
                });
                match decoded {
                    Ok(Err(reason)) => out.push(reason),
                    Err(_) => out.push("an effect payload panicked while decoding".to_string()),
                    Ok(Ok(())) => {}
                }
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|item| effect_decode_errors(item, out)),
        _ => {}
    }
}

/// Behavioural gate: resolve the IR's spell effect in a main phase and ask the
/// engine's own legality query which cards the caster may now play.
fn behave(input: &str) -> Result<(), String> {
    use ironsmith::decision::{LegalAction, compute_legal_actions};
    use ironsmith::effects::{EffectContext, execute_effect};
    use ironsmith::{GameState, ObjectId, PlayerId, Zone};

    let wire = serde_json::from_str(input).map_err(|e| format!("schema rejected: {e}"))?;
    let definition = materialize_definition(wire).map_err(|e| format!("materialize failed: {e:?}"))?;
    let compile = |name: &str, text: &str| {
        ironsmith_tools::parse_card_definition_with_runtime_builder(name, text, false)
            .map_err(|e| format!("fixture {name}: {e:?}"))
    };
    let land = compile("Fixture Land", "Type: Land")?;
    let spell = compile("Fixture Artifact", "Mana cost: {0}\nType: Artifact")?;
    let a = PlayerId::from_index(0);
    let b = PlayerId::from_index(1);

    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.turn.active_player = a;
    game.turn.phase = ironsmith::game_state::Phase::FirstMain;
    game.turn.step = None;
    game.turn.priority_player = Some(a);

    // (label, id, should the caster be able to play it once the spell resolved)
    let mut cards: Vec<(&str, ObjectId, bool)> = Vec::new();
    for (label, def, owner, zone, face_down, expected) in [
        ("own face-up land in exile", &land, a, Zone::Exile, false, true),
        ("own face-up spell in exile", &spell, a, Zone::Exile, false, true),
        ("own face-down land in exile", &land, a, Zone::Exile, true, false),
        ("own face-down spell in exile", &spell, a, Zone::Exile, true, false),
        ("opponent's face-up land in exile", &land, b, Zone::Exile, false, false),
        ("opponent's face-up spell in exile", &spell, b, Zone::Exile, false, false),
        ("own land in graveyard", &land, a, Zone::Graveyard, false, false),
        ("own spell in graveyard", &spell, a, Zone::Graveyard, false, false),
    ] {
        let id = game.create_object_from_definition(def, owner, zone);
        if face_down {
            game.set_face_down(id);
        }
        cards.push((label, id, expected));
    }
    let playable = |game: &GameState, id: ObjectId| -> Result<bool, String> {
        Ok(compute_legal_actions(game, a)
            .map_err(|e| format!("legal actions: {e:?}"))?
            .iter()
            .any(|action| match action {
                LegalAction::PlayLand { land_id } => *land_id == id,
                LegalAction::CastSpell { spell_id, .. } => *spell_id == id,
                _ => false,
            }))
    };
    let mut failures = 0;
    let mut report = |label: &str, phase: &str, actual: bool, expected: bool| {
        let ok = actual == expected;
        if !ok {
            failures += 1;
        }
        println!(
            "{} {phase:<16} {label:<36} playable={actual:<5} expected={expected}",
            if ok { "ok  " } else { "FAIL" }
        );
    };
    for (label, id, _) in &cards {
        report(label, "before resolve", playable(&game, *id)?, false);
    }

    // The resolved sorcery sits in its owner's graveyard; the grant keeps its id as source.
    let source = game.create_object_from_definition(&definition, a, Zone::Graveyard);
    let mut ctx = EffectContext::new_default(source, a);
    let program = definition.spell_effect.as_ref().ok_or("IR has no spell effect")?;
    for effect in program.flattened_default_effects() {
        execute_effect(&mut game, effect, &mut ctx).map_err(|e| format!("execute: {e:?}"))?;
    }
    for (label, id, expected) in &cards {
        report(label, "after resolve", playable(&game, *id)?, *expected);
    }
    let late = game.create_object_from_definition(&spell, a, Zone::Exile);
    report("own spell exiled after resolution", "after resolve", playable(&game, late)?, true);

    ironsmith::turn::execute_cleanup_step(&mut game);
    game.turn.phase = ironsmith::game_state::Phase::FirstMain;
    game.turn.step = None;
    game.turn.priority_player = Some(a);
    for (label, id, _) in cards.iter().take(2) {
        report(label, "after cleanup", playable(&game, *id)?, false);
    }
    println!("behaviour gate: {}", if failures == 0 { "PASS".to_string() } else { format!("FAIL ({failures})") });
    Ok(())
}

fn main() {
    let worker = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(run)
        .expect("spawn");
    if let Err(err) = worker.join().expect("join") {
        eprintln!("Error: {err}");
        std::process::exit(1);
    }
}
