//! Persistent workers for the belief training schedule. Only the immutable
//! card definitions and model parameters are shared between threads.
use crate::{
    Agent, CardDefinition, Model, PlayerId, Seat, catalog, deal_views, duel,
    guide::belief::{Examples, Trainer},
    interaction::Lists,
    opening,
};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::HashMap,
    io::{self, Write},
    rc::Rc,
    time::Instant,
};

#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Clone, Copy, serde::Deserialize)]
struct Job(u64, [usize; 2], #[serde(default)] Option<usize>);

fn play(
    Job(seed, pair, ui): Job,
    knobs: Option<crate::guide::Knobs>,
    expert: bool,
    decks: &[Vec<CardDefinition>],
    model: Option<&'static Model>,
    trainer: Trainer,
    cache: &mut HashMap<[usize; 2], Lists>,
) -> Result<Vec<u8>, String> {
    let start = Instant::now();
    let mut order = pair;
    if seed & 1 != 0 {
        order.swap(0, 1);
    }
    let views = order.map(|i| decks[i].as_slice());
    let lists = cache
        .entry(order)
        .or_insert_with(|| Lists::new(views))
        .clone();
    let mut game = deal_views(seed, views, "normal");
    let mut agent = Agent::new([model.map_or(Seat::Random, Seat::Network); 2], 0, false);
    let scratch = std::env::var_os("IRONSMITH_SCRATCH").is_some();
    if scratch {
        assert!(trainer.full && !expert);
        for i in 0..2 {
            if ui != Some(i) {
                agent.scratch[i] = true;
                agent.seats[i] = Seat::Random;
            }
        }
    }
    agent.spells = true;
    agent.planner.budget = Some(0);
    let log = Rc::new(RefCell::new(Examples::default()));
    log.borrow_mut().seed = seed;
    trainer.attach(&mut agent, log.clone());
    if expert {
        let k = knobs.ok_or("missing expert settings")?;
        let new = || crate::guide::Guide::with_knobs(views, crate::guide::PolicyKind::IronSmith, k);
        let controllers = [new()?, new()?];
        agent.forge_delegate = [crate::guide::delegation(k.manual); 2];
        let trace = log.clone();
        agent.guide = Some(Rc::new(move |a, g, r, q, s, c| {
            // Continuations reuse the previous port. Wrap each new hook exactly once.
            let old = a.port.as_ref().map(|p| p.hook.clone());
            controllers[c.player().index()].prepare(a, g, r, q, s, c);
            if let Some(port) = a.port.as_mut() {
                if old
                    .as_ref()
                    .is_some_and(|prev| Rc::ptr_eq(prev, &port.hook))
                {
                    return;
                }
                let original = port.hook.clone();
                let trace = trace.clone();
                port.hook = Rc::new(move |g, l, p, source, items, base, seq| {
                    let pick = original(g, l, p, source, items, base, seq);
                    trainer.record_expert(&mut trace.borrow_mut(), g, p, source, items, pick);
                    pick
                });
            }
        }));
    } else if let Some(seat) = ui {
        let k = knobs.ok_or("missing UI weights")?;
        let controller =
            crate::guide::Guide::with_knobs(views, crate::guide::PolicyKind::IronSmith, k)?;
        agent.forge_delegate[seat] = crate::guide::delegation(k.manual);
        let actor = agent.guide.take().unwrap();
        let ui_port = RefCell::new(None);
        agent.guide = Some(Rc::new(move |a, g, r, q, s, c| {
            if c.player().index() == seat {
                if scratch {
                    a.port = ui_port.borrow_mut().take();
                    let seats = a.scratch;
                    a.scratch = [false; 2];
                    controller.prepare(a, g, r, q, s, c);
                    a.scratch = seats;
                    *ui_port.borrow_mut() = a.port.clone();
                } else {
                    controller.prepare(a, g, r, q, s, c)
                }
            } else {
                actor(a, g, r, q, s, c)
            }
        }));
    }
    for (i, deck) in views.into_iter().enumerate() {
        agent.forge[i].register_deck(deck);
        let p = PlayerId::from_index(i as u8);
        if agent.scratch[i] || opening::enabled(&agent, p) {
            let plan = opening::Plan::new(agent.seats[i], &lists.starting()[i]);
            let n = if agent.scratch[i] {
                opening::scratch_redraw(&mut game, p, seed, |g, items| {
                    trainer.scratch(&mut log.borrow_mut(), g, p, None, items, None)
                })?
            } else if trainer.full && ui != Some(i) {
                opening::redraw_policy(&mut game, p, seed, plan, None, |g, items, b| {
                    trainer.decide(&mut log.borrow_mut(), g, p, None, items, b)
                })?
            } else {
                let first = if (expert || ui == Some(i)) && knobs.is_some_and(|k| k.opening) {
                    opening::competitive_redraw(&game, p, &lists)
                } else {
                    None
                };
                if expert {
                    opening::redraw_policy(&mut game, p, seed, plan, first, |g, items, b| {
                        trainer.record_expert(&mut log.borrow_mut(), g, p, None, items, b);
                        b
                    })?
                } else {
                    opening::redraw_with_first(&mut game, p, seed, plan, first)?
                }
            };
            if n > 0 {
                agent.events[i].insert("mulligans", n as _);
            }
        }
    }
    game.set_random_seed(seed);
    let (winner, error) = match duel::play((game, lists), &mut agent) {
        Ok(w) => (w, None),
        Err(e) => (None, Some(e)),
    };
    let mut log = log.borrow_mut();
    let chosen: Vec<_> = log
        .rows
        .iter()
        .enumerate()
        .flat_map(|(i, rows)| rows.iter().map(move |row| (i, row)))
        .collect();
    let mut report = json!({"seed":seed,"pair":pair,"winner":winner,"error":error,"coverage":log.coverage,
        "chosen":chosen,"ms":start.elapsed().as_millis()});
    if scratch {
        report["rejected"] = json!(agent.payments.rejected);
        report["events"] = json!(agent.events);
        report["end"] = json!(agent.scratch_port.as_ref().and_then(|p| p.end));
        report["counts"] = json!(agent.prompts.counts);
    }
    if !log.positions.is_empty() {
        report["positions"] = Value::Array(std::mem::take(&mut log.positions));
    }
    let mut bytes = serde_json::to_vec(&report).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let [pool, pilot, value, workers, extra @ ..] = args else {
        return Err("belief-play POOL PILOT VALUE WORKERS [Q]".into());
    };
    let workers = workers.parse::<usize>().map_err(|e| e.to_string())?;
    if !(1..=64).contains(&workers) || extra.len() > 1 {
        return Err("invalid worker count or models".into());
    }
    let data: Value = serde_json::from_slice(&std::fs::read(pool).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let entries = data["decks"].as_array().ok_or("missing decks")?;
    if entries.iter().any(|d| d["format"] != "legacy") || !data["links"].is_null() {
        return Err("expected single-face creature training pool".into());
    }
    let jobs: Vec<Job> = serde_json::from_reader(io::stdin().lock()).map_err(|e| e.to_string())?;
    if jobs.iter().any(|Job(_, pair, ui)| {
        ui.is_some_and(|v| v > 1) || pair.iter().any(|&i| i >= entries.len())
    }) {
        return Err("invalid pair".into());
    }
    let model =
        if std::env::var_os("IRONSMITH_SCRATCH").is_some() && jobs.iter().all(|j| j.2.is_none()) {
            None
        } else {
            let model: &'static Model = Box::leak(Box::new(Model::load(pilot)?));
            if model.value.is_some() || model.combat.as_ref().is_some_and(|m| m.lookahead) {
                return Err("requires direct pilot".into());
            }
            Some(model)
        };
    let trainer = Trainer::load(value, extra.first())?;
    let expert = std::env::var_os("IRONSMITH_UI_EXPERT").is_some();
    let mixed = jobs.iter().any(|j| j.2.is_some());
    if expert && (mixed || trainer.full || !extra.is_empty()) {
        return Err("expected only UI seats".into());
    }
    let knobs = if expert || mixed {
        if !expert && !trainer.full {
            return Err("UI training needs full transformer".into());
        }
        Some(crate::guide::Knobs::parse(
            &std::env::var("IRONSMITH_MATCH_WEIGHTS").map_err(|e| e.to_string())?,
        )?)
    } else {
        None
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .stack_size(64 * 1024 * 1024)
        .start_handler(|_| {
            ironsmith::game_loop::set_priority_analysis_bounded(true);
            ironsmith::game_loop::set_priority_analysis_bounded_proof_budget(0);
        })
        .build()
        .map_err(|e| e.to_string())?;
    // Rayon preserves schedule order. Bound the live output even on long runs.
    // Compilation is expensive even on tiny training runs. Compile deck
    // pairs concurrently, keeping the original input order and validation.
    catalog::register_dungeons()?;
    let indices: Vec<_> = (0..entries.len()).collect();
    let groups: Result<Vec<_>, String> = pool.install(|| {
        indices
            .par_chunks(2)
            .map(|indices| catalog::decks(&data, [indices[0],*indices.last().unwrap()])
                    .map(|pair|pair.into_iter().take(indices.len()).collect::<Vec<_>>()))
            .collect()
    });
    let decks: Vec<_> = groups?.into_iter().flatten().collect();
    if std::env::var_os("IRONSMITH_SCRATCH").is_some() {
        Trainer::verify_private(&deal_views(42, [&decks[0], &decks[1]], "normal"));
    }
    let started = Instant::now();
    let mut done = 0;
    for chunk in jobs.chunks(256) {
        let rows: Vec<_> = pool.install(|| {
            chunk
                .par_iter()
                .map_init(HashMap::new, |cache, &job| {
                    play(job, knobs, expert, &decks, model, trainer, cache)
                })
                .collect()
        });
        for row in rows {
            out.write_all(&row?).map_err(|e| e.to_string())?;
        }
        out.flush().map_err(|e| e.to_string())?;
        done += chunk.len();
        if jobs.len() > 256 {
            eprintln!("wrote {done}/{} games", jobs.len());
        }
    }
    eprintln!(
        "{} scheduled games in {:.3}s after initialization",
        jobs.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}
