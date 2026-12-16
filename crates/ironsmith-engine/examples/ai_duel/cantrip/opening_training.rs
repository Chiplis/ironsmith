//! Recover opening decisions for archived training games without replaying the games.
//! A single process caches compiled training lists. No library contents leave the reader.
use super::{CardDefinition, Model, Seat, catalog, deal_format, load, opening, print_json};
use ironsmith::engine::prelude::GameState;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead},
};

fn hand(game: &GameState, seat: usize) -> Result<Vec<String>, String> {
    let mut names = game.players[seat]
        .hand
        .iter()
        .map(|&id| {
            game.object(id)
                .map(|v| v.name.to_string())
                .ok_or_else(|| "missing opening card".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    names.sort();
    Ok(names)
}

fn record(
    decks: &[Vec<CardDefinition>; 2],
    fmt: &str,
    model: &Model,
    seed: u64,
) -> Result<Value, String> {
    let (mut g, lists) = deal_format(seed, decks, fmt);
    let mut seats = Vec::new();
    for i in 0..2 {
        let p = g.players[i].id;
        let plan = opening::Plan::new(Seat::Network(model), &lists.starting()[i]);
        let first = hand(&g, i)?;
        let redraw = opening::wants_redraw(&g, p, plan, true);
        let n = opening::redraw_with_first(&mut g, p, seed, plan, None)?;
        let kept = hand(&g, i)?;
        if first.len() != 7 || (n > 0) != redraw || kept.len() + n != 7 || (n == 0 && first != kept)
        {
            return Err("inconsistent London opening".into());
        }
        seats.push(json!({"initial":{"actor":i,"hand":first,"redraw":redraw},"kept":kept}));
    }
    Ok(json!({"seed":seed,"seats":seats}))
}

pub(super) fn run() -> Result<(), String> {
    let corpus = load("train.json")?;
    let model = Model::load("v115.json")?;
    if !model.opening {
        return Err("need London pilot".into());
    }
    let mut cache = BTreeMap::new();
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let (pair, seeds): ([usize; 2], Vec<u64>) =
            serde_json::from_str(&line).map_err(|e| e.to_string())?;
        let fmt = corpus["decks"][pair[0]]["format"]
            .as_str()
            .ok_or("missing deck")?;
        if pair[0] == pair[1]
            || seeds.is_empty()
            || seeds.len() > 32
            || !matches!(
                fmt,
                "legacy" | "modern" | "pauper" | "pioneer" | "standard" | "vintage"
            )
            || pair.iter().any(|&i| {
                corpus["decks"][i]["split"] != "train" || corpus["decks"][i]["format"] != fmt
            })
        {
            return Err("need two different training lists in one format".into());
        }
        for id in pair {
            if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(id) {
                let [deck, _] = catalog::decks(&corpus, [id, id])?;
                slot.insert(deck);
            }
        }
        let decks = pair.map(|i| cache[&i].clone());
        let records = seeds
            .into_iter()
            .map(|s| record(&decks, fmt, &model, s))
            .collect::<Result<Vec<_>, _>>()?;
        print_json(&json!({"pair":pair,"games":records}))?;
    }
    Ok(())
}
