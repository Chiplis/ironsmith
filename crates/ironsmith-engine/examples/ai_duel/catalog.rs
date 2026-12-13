//! One fixed pair per worker. Cache compiled faces across repeated deals.
use crate::{Agent, CardDefinition, Model, Seat, deal, play};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Write},
};

fn decks(data: &Value, pair: [usize; 2]) -> Result<[Vec<CardDefinition>; 2], String> {
    let mut cache = BTreeMap::new();
    let mut decks = [vec![], vec![]];
    for (deck, i) in decks.iter_mut().zip(pair) {
        let main = data["decks"][i]["main"]
            .as_object()
            .ok_or("missing mainboard")?;
        for (name, qty) in main {
            let count = qty
                .as_u64()
                .filter(|n| (1..=60).contains(n))
                .ok_or("invalid count")?;
            if !cache.contains_key(name) {
                let text = data["cards"][name]
                    .as_str()
                    .ok_or_else(|| format!("missing {name}"))?;
                let d =
                    ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false)
                        .map_err(|e| format!("{name}: {e}"))?;
                if ironsmith::cards::generated_definition_has_unimplemented_content(&d) {
                    return Err(format!("incomplete {name}"));
                }
                cache.insert(name, d);
            }
            deck.extend(std::iter::repeat_n(cache[name].clone(), count as usize));
        }
        if deck.len() != 60 {
            return Err("expected a complete 60-card mainboard".into());
        }
    }
    Ok(decks)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let [file, left, right, old, new] = args else {
        return Err("catalog DECKS.json LEFT_IDX RIGHT_IDX V13.json CANDIDATE.json".into());
    };
    let data: Value = serde_json::from_slice(&std::fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let index = |s: &str| s.parse::<usize>().map_err(|e| e.to_string());
    let pair = [index(left)?, index(right)?];
    let decks = decks(&data, pair)?;
    let old = Model::load(old)?;
    let new = Model::load(new)?;
    for model in [&old, &new] {
        if model.value.is_some() || model.combat.as_ref().is_some_and(|m| m.lookahead) {
            return Err("catalog games require public-state policies".into());
        }
    }
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        // candidate seat 2 = two baseline seats, probe 0 = no intervention
        let [seed, seat, probe]: [u64; 3] =
            serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        if seat > 2 || (probe != 0 && seat != 2) {
            return Err("invalid candidate or probe".into());
        }
        let mut seats = [Seat::Network(&old); 2];
        if seat < 2 {
            seats[seat as usize] = Seat::Network(&new)
        }
        let mut agent = Agent::new(seats, seed, false);
        agent.spells = true;
        agent.prompts.trace = true;
        agent.prompts.probe = probe as usize;
        let result = play(deal(seed, &decks), &mut agent);
        let (winner, error) = match result {
            Ok(w) => (w, None),
            Err(e) => (None, Some(e)),
        };
        let t = agent.prompts;
        let report = json!({"pair":pair,"seed":seed,"seat":seat,"probe":probe,"winner":winner,
            "error":error,"turn":t.turn,"categories":t.counts,"menus":t.menus,
            "cancelled":t.cancelled,"material":t.material});
        writeln!(out, "{report}")
            .and_then(|_| out.flush())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
