//! Card-by-card vs batched Verified-mode consultations ("reveal cards until").
//!
//! Run with
//! `cargo run -p ironsmith-verifier-ziffle --release --example consult_batch_benchmark -- [rtt_ms]`.
//!
//! The crypto costs are measured on this machine through the public byte API
//! (the same calls the browser makes through the verifier wasm, so expect the
//! browser to be slower by a constant factor). The network part is a model
//! built from the transport's message sequence:
//!
//! Card by card, every revealed card is one signed action:
//! - reveal-token request to every other seat (1 RTT, parallel),
//! - quorum vote (1 RTT),
//! - each seat builds 1 token, the owner and every peer reveal 1 card.
//!
//! Batched with a peek:
//! - the peek answer: tokens for the whole unseen library (1 RTT), the owner
//!   reveals it privately, quorum vote (1 RTT);
//! - the reveal answer: openings reuse the cached tokens (no RTT), then the
//!   unseen remainder is re-randomized by a shuffle ceremony (one step per
//!   seat in sequence, 1 RTT per remote seat, verified by every seat), quorum
//!   vote (1 RTT). With an empty remainder there is no ceremony.
//!
//! Engine replay work is not counted here: the card-by-card flow also replays
//! the whole resolution once per card on every seat (three times per seat:
//! token authorization, quorum dry run, apply). See the ignored
//! `verified_consult_engine_replay_benchmark` test (run through ironsmith-web-session).

use ironsmith_verifier_ziffle::{Operation, execute, execute_keygen};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::Instant;

fn run(operation: Operation, deck_count: usize, input: &Value) -> (Value, f64) {
    let bytes = serde_json::to_vec(input).unwrap();
    let start = Instant::now();
    let result = if operation == Operation::Keygen {
        execute_keygen(&bytes)
    } else {
        execute(operation, deck_count, &bytes)
    }
    .unwrap();
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    (serde_json::from_slice(&result).unwrap(), ms)
}

struct Ceremony {
    ceremony: Value,
    identities: Vec<Value>,
    shuffle_step_ms: f64,
    owner_step_ms: f64,
    verify_ms: f64,
}

/// Whether seat 0's genesis step seals its deck (private decklists): reveals
/// then open through the seal table. Second CLI argument `sealed`.
fn sealed_mode() -> bool {
    std::env::args().nth(2).is_some_and(|arg| arg == "sealed")
}

fn ceremony(deck_count: usize, seats: usize, sealed: bool) -> Ceremony {
    let context = format!("consult-batch-benchmark-{deck_count}-{seats}");
    let identities: Vec<Value> = (0..seats)
        .map(|player| {
            run(
                Operation::Keygen,
                deck_count,
                &json!({"deckCount":deck_count,"context":context,"entropyHex":format!("01{player:02x}")}),
            )
            .0
        })
        .collect();
    let keys: Vec<Value> = identities
        .iter()
        .enumerate()
        .map(|(player, key)| {
            json!({"player":player,"publicKeyHex":key["publicKeyHex"],"ownershipProofHex":key["ownershipProofHex"]})
        })
        .collect();
    let mut ceremony = json!({"deckCount":deck_count,"context":context,"keys":keys,"steps":[]});
    let mut step_ms = 0.0;
    let mut owner_step_ms = 0.0;
    for player in 0..seats {
        let mut input = ceremony.clone();
        input["shuffler"] = json!(player);
        input["entropyHex"] = json!(format!("aa{player:02x}"));
        if sealed && player == 0 {
            let openings: Vec<Value> = (0..deck_count)
                .map(|slot| json!({"slot": slot, "card": format!("Card {slot}"), "salt": format!("{slot:064x}")}))
                .collect();
            input["seal"] = json!({"openings": openings});
        }
        let (step, ms) = run(Operation::BuildShuffleStep, deck_count, &input);
        step_ms += ms;
        if player == 0 {
            owner_step_ms = ms;
        }
        ceremony["steps"].as_array_mut().unwrap().push(step);
    }
    let (_, verify_ms) = run(Operation::VerifyShuffle, deck_count, &ceremony);
    Ceremony {
        ceremony,
        identities,
        shuffle_step_ms: step_ms / seats as f64,
        owner_step_ms,
        verify_ms,
    }
}

/// Every seat's tokens for `positions`; returns the tokens and the slowest
/// seat's build time (seats build in parallel).
fn tokens(setup: &Ceremony, deck_count: usize, positions: &[usize]) -> (Vec<Value>, f64) {
    let mut all = Vec::new();
    let mut slowest: f64 = 0.0;
    for (player, identity) in setup.identities.iter().enumerate() {
        let mut input = setup.ceremony.clone();
        input["cardPositions"] = json!(positions);
        input["publicKeyHex"] = identity["publicKeyHex"].clone();
        input["secretKeyHex"] = identity["secretKeyHex"].clone();
        input["entropyHex"] = json!(format!("cc{player:02x}"));
        let (result, ms) = run(Operation::BuildRevealTokens, deck_count, &input);
        slowest = slowest.max(ms);
        all.extend(result.as_array().unwrap().iter().cloned());
    }
    (all, slowest)
}

fn reveal(setup: &Ceremony, deck_count: usize, tokens: &[Value], positions: &[usize]) -> f64 {
    let mut input = setup.ceremony.clone();
    input["tokens"] = json!(tokens);
    input["cardPositions"] = json!(positions);
    let (revealed, ms) = run(Operation::RevealCards, deck_count, &input);
    assert_eq!(revealed.as_array().unwrap().len(), positions.len());
    ms
}

struct Costs {
    token_one_ms: f64,
    reveal_one_ms: f64,
    token_all_ms: f64,
    reveal_all_ms: f64,
    owner_step_ms: f64,
    genesis_verify_ms: f64,
}

fn costs(deck_count: usize, seats: usize) -> Costs {
    let setup = ceremony(deck_count, seats, sealed_mode());
    let (one, token_one_ms) = tokens(&setup, deck_count, &[0]);
    let reveal_one_ms = reveal(&setup, deck_count, &one, &[0]);
    let positions: Vec<usize> = (0..deck_count).collect();
    let (all, token_all_ms) = tokens(&setup, deck_count, &positions);
    let reveal_all_ms = reveal(&setup, deck_count, &all, &positions);
    Costs {
        token_one_ms,
        reveal_one_ms,
        token_all_ms,
        reveal_all_ms,
        owner_step_ms: setup.owner_step_ms,
        genesis_verify_ms: setup.verify_ms,
    }
}

fn main() {
    let rtt_ms: f64 = std::env::args().nth(1).and_then(|arg| arg.parse().ok()).unwrap_or(60.0);
    let mut cost_cache: HashMap<(usize, usize), Costs> = HashMap::new();
    let mut shuffle_cache: HashMap<(usize, usize), (f64, f64)> = HashMap::new();

    println!(
        "Verified consultation: card by card vs batched peek (RTT {rtt_ms} ms{})",
        if sealed_mode() { ", sealed owner deck" } else { "" }
    );
    println!(
        "{:>7} {:>5} {:>9} {:>6} | {:>8} {:>11} | {:>8} {:>11} | {:>7}",
        "library", "seats", "revealed", "left", "actions", "card/card", "actions", "batched", "speedup"
    );
    for &library in &[40usize, 60, 99] {
        for &seats in &[2usize, 3, 4] {
            // Hit near the top, mid-library, and naming a card that is not
            // there (Thassa's Oracle lines exile the whole library).
            for &revealed in &[3usize, 7, library / 2, library] {
                let left = library - revealed;
                let c = cost_cache.entry((library, seats)).or_insert_with(|| costs(library, seats));
                // Card by card.
                let per_card = 2.0 * rtt_ms + c.token_one_ms + 2.0 * c.reveal_one_ms;
                let card_by_card = revealed as f64 * per_card;
                // Batched: peek answer.
                let peek = rtt_ms + c.token_all_ms + c.reveal_all_ms + rtt_ms;
                // Reveal answer: proofs from cached tokens, every peer checks
                // the run (scaled from the full-library reveal), ceremony.
                let run_check = c.reveal_all_ms * revealed as f64 / library as f64;
                let ceremony_ms = if left >= 2 {
                    let (step, verify) = *shuffle_cache.entry((left.max(2), seats)).or_insert_with(|| {
                        let setup = ceremony(left.max(2), seats, false);
                        (setup.shuffle_step_ms, setup.verify_ms)
                    });
                    seats as f64 * step + (seats - 1) as f64 * rtt_ms + verify
                } else {
                    0.0
                };
                let reveal_answer = 2.0 * run_check + ceremony_ms + rtt_ms;
                let batched = peek + reveal_answer;
                println!(
                    "{:>7} {:>5} {:>9} {:>6} | {:>8} {:>9.0}ms | {:>8} {:>9.0}ms | {:>6.1}x",
                    library, seats, revealed, left, revealed, card_by_card, 2, batched,
                    card_by_card / batched
                );
            }
        }
    }
    println!();
    println!("Measured crypto (ms, this machine):");
    let mut keys: Vec<_> = cost_cache.keys().copied().collect();
    keys.sort();
    for key in keys {
        let c = &cost_cache[&key];
        println!(
            "  library {:>3}, {} seats: 1 token {:.2}, reveal 1 {:.2}, all tokens {:.1}, reveal all {:.1}; genesis owner step {:.1}, verify {:.1}",
            key.0, key.1, c.token_one_ms, c.reveal_one_ms, c.token_all_ms, c.reveal_all_ms,
            c.owner_step_ms, c.genesis_verify_ms
        );
    }
    let mut keys: Vec<_> = shuffle_cache.keys().copied().collect();
    keys.sort();
    for key in keys {
        let (step, verify) = shuffle_cache[&key];
        println!(
            "  re-randomize {:>3} cards, {} seats: step {:.1} each, verify {:.1}",
            key.0, key.1, step, verify
        );
    }
}
