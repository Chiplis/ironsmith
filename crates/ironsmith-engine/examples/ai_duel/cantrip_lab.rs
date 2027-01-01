//! Native challenger. Linked only by cantrip/build.py against the pinned encoder.
#![allow(dead_code)]
include!("shared.rs");
mod academy_lab;
mod belief;
mod catalog;
mod defense_lab;
#[path = "cantrip/deltas.rs"]
mod deltas;
#[path = "cantrip/formation.rs"]
mod formation;
mod horizon_lab;
#[path = "cantrip/opening_training.rs"]
mod opening_training;
#[path = "cantrip/relay.rs"]
mod relay;
#[path = "cantrip/reserve.rs"]
mod reserve_plan;
#[path = "cantrip/view.rs"]
mod view;
use duel::Duel;
use ironsmith::{ObjectId, decision::GameResult};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    io::{self, Write},
};
#[derive(Default)]
struct Flow {
    expanded: [bool; 2],
    mulligans: [u8; 2],
    names: BTreeMap<String, u32>,
    rows: Vec<Value>,
    labels: bool,
    stream: bool,
    live: bool,
    watch: bool,
    full: bool,
    prefix: Vec<usize>,
    cursor: usize,
    failed: bool,
    skipped: usize,
    // Offline collection can seek to a prompt in a teacher game and run
    // a sampled continuation without serializing each intermediate menu.
    seek: usize,
    automatic: Vec<usize>,
    rollout: bool,
    rollout_work: usize,
    limited: bool,
    replay_as: Option<usize>,
    evidence: Option<coach::Evidence>,
    draw_history: [coach::DrawHistory; 2],
    owners: Vec<usize>,
    replayed: Vec<usize>,
    inspect_next: Option<usize>,
    follow: Option<Value>,
    declaration: Option<formation::Declaration>,
    reserve: Option<reserve_plan::Plan>,
    relay: Option<relay::Trace>,
    script: Option<relay::Script>,
    // Set only by the training-only paired trajectory collector.
    intervention: Option<deltas::Intervention>,
}
thread_local! {static FLOW:RefCell<Flow>=RefCell::new(Flow::default());}
fn hook(
    g: &GameState,
    l: &interaction::Lists,
    p: PlayerId,
    src: Option<ObjectId>,
    items: &[port::Item],
    base: usize,
    sequence: Option<port::Sequence<'_>>,
) -> usize {
    FLOW.with(|cell| {
        let mut f = cell.borrow_mut();
        if f.rollout && f.limited {
            f.rollout_work += 1;
            if f.rollout_work > 160 {
                f.failed = true;
                return base;
            }
        }
        if f.stream && !f.rows.is_empty() {
            return base;
        }
        if f.rollout && f.cursor == f.prefix.len() {
            if f.intervention.is_some() {
                if f.intervention
                    .as_ref()
                    .is_some_and(|capture| capture.finished())
                {
                    return base;
                }
                let f = &mut *f;
                if let Some(view) = view::encode_into(
                    g,
                    l,
                    p,
                    src,
                    items,
                    &f.names,
                    false,
                    f.expanded[p.index()].then_some(f.mulligans),
                    sequence,
                    f.full && f.expanded[p.index()],
                    f.intervention.as_mut().unwrap().blobs.as_mut(),
                ) {
                    return f
                        .intervention
                        .as_mut()
                        .unwrap()
                        .visit(p.index(), items, base, view);
                }
                return base;
            }
            if f.relay.as_ref().is_some_and(|t| t.tracking(g, p))
                || f.script.as_ref().is_some_and(|s| s.tracking(g, p))
            {
                // Only prompts actually visible to the acting seat enter
                // the continuation, even when the opponent acts in between.
                if let Some(mut row) = view::encode(
                    g,
                    l,
                    p,
                    src,
                    items,
                    &f.names,
                    false,
                    f.expanded[p.index()].then_some(f.mulligans),
                    sequence,
                    f.full && f.expanded[p.index()],
                ) {
                    row["base"] = json!(base);
                    if let Some(script) = f.script.as_mut() {
                        return script.next(row, items, base);
                    }
                    return f.relay.as_mut().unwrap().next(row, items, base);
                }
                return base;
            }
            if let Some(pass) = f
                .reserve
                .as_ref()
                .and_then(|plan| plan.intercept(g, p, items, base))
            {
                let Some(mut row) = view::encode(
                    g,
                    l,
                    p,
                    src,
                    items,
                    &f.names,
                    false,
                    f.expanded[p.index()].then_some(f.mulligans),
                    sequence,
                    f.full && f.expanded[p.index()],
                ) else {
                    f.failed = true;
                    return base;
                };
                row["base"] = json!(base);
                f.reserve
                    .as_mut()
                    .unwrap()
                    .steps
                    .push(json!({"row":row, "pick":pass}));
                return pass;
            }
            if f.declaration.as_ref().is_some_and(|d| d.accepts(p, items)) {
                let Some(mut view) = view::encode(
                    g,
                    l,
                    p,
                    src,
                    items,
                    &f.names,
                    false,
                    f.expanded[p.index()].then_some(f.mulligans),
                    sequence,
                    f.full && f.expanded[p.index()],
                ) else {
                    f.failed = true;
                    return base;
                };
                view["base"] = json!(base);
                return f.declaration.as_mut().unwrap().pick(g, items, base, view);
            }
            if let Some(script) = f.declaration.as_mut() {
                script.active = false;
            }
            if let Some(seat) = f.inspect_next.take()
                && seat == p.index()
                && let Some(mut v) = view::encode(
                    g,
                    l,
                    p,
                    src,
                    items,
                    &f.names,
                    false,
                    f.expanded[seat].then_some(f.mulligans),
                    sequence,
                    f.full && f.expanded[seat],
                )
            {
                v["base"] = json!(base);
                f.follow = Some(v);
            }
            return base;
        }
        if let Some(mut v) = view::encode(
            g,
            l,
            p,
            src,
            items,
            &f.names,
            f.labels,
            f.expanded[p.index()].then_some(f.mulligans),
            sequence,
            f.full && f.expanded[p.index()],
        ) {
            f.owners.push(p.index());
            if f.stream && !f.rollout && f.replay_as.is_none() {
                f.draw_history[p.index()].observe(g, p.index());
            }
            // Both the contents and the number of opposing menus depend
            // on hidden cards. Reconstruct them on the sampled world.
            if f.replay_as.is_some_and(|seat| seat != p.index()) {
                f.replayed.push(base);
                return base;
            }
            if f.cursor < f.prefix.len() {
                let i = f.prefix[f.cursor];
                if f.replay_as.is_some() {
                    f.replayed.push(i);
                }
                f.cursor += 1;
                if i >= items.len() {
                    f.failed = true;
                    return base;
                }
                return i;
            }
            if f.seek > 0 {
                f.seek -= 1;
                f.automatic.push(base);
                return base;
            }
            v["base"] = json!(base);
            // Stream on the real game. A watched step keeps its intervening
            // choices and can pause at the first prompt needing a fork.
            if f.live {
                if f.watch {
                    v["watching"] = json!(true);
                }
                if print_json(&v).is_err() {
                    std::process::exit(1)
                }
                let mut buf = String::new();
                if io::stdin().read_line(&mut buf).unwrap_or(0) == 0 {
                    std::process::exit(0)
                }
                let cmd = serde_json::from_str::<Value>(&buf).unwrap_or_default();
                if f.watch && cmd[0] == "checkpoint" {
                    let mut evidence = coach::Evidence::at_prompt(g, l, p.index());
                    evidence.history = std::mem::take(&mut f.draw_history[p.index()]);
                    f.evidence = Some(evidence);
                    v.as_object_mut().unwrap().remove("watching");
                    f.rows.push(v);
                    return base;
                }
                if cmd[0] == "play"
                    && let Some(i) = cmd[1].as_u64()
                    && (i as usize) < items.len()
                {
                    if f.watch {
                        f.automatic.push(i as usize);
                    }
                    return i as usize;
                }
                f.failed = true;
            } else {
                let mut evidence = coach::Evidence::at_prompt(g, l, p.index());
                evidence.history = std::mem::take(&mut f.draw_history[p.index()]);
                f.evidence = Some(evidence);
                f.rows.push(v)
            }
        } else {
            f.skipped += 1
        }
        base
    })
}
struct Setup {
    decks: [Vec<CardDefinition>; 2],
    fmt: String,
    model: Model,
    rival: Option<Model>,
    expanded: bool,
    mixed: bool,
    independent_combat: bool,
    full: bool,
}
impl Setup {
    fn start(&self, seed: u64, candidate: usize) -> Result<(Duel, Agent<'_>), String> {
        self.prepare(
            deal_format(seed, &self.decks, &self.fmt),
            seed,
            candidate,
            None,
        )
    }
    fn prepare(
        &self,
        (mut g, lists): (GameState, interaction::Lists),
        seed: u64,
        candidate: usize,
        first: Option<(usize, bool)>,
    ) -> Result<(Duel, Agent<'_>), String> {
        let mut seats = [Seat::Network(&self.model); 2];
        if candidate < 2
            && let Some(m) = &self.rival
        {
            seats[candidate ^ 1] = Seat::Network(m)
        }
        let mut a = Agent::new(seats, seed, false);
        a.lists = lists;
        a.spells = true;
        a.planner.load([&self.decks[0], &self.decks[1]]);
        a.prompts.trace = true;
        let expanded = std::array::from_fn(|i| self.expanded && (!self.mixed || candidate == i));
        let mut mulligans = [0u8; 2];
        a.port = Some(Box::new(port::Port {
            scratch: false,
            tactical_costs: false,
            hook: std::rc::Rc::new(hook),
            full: self.full,
            independent_combat: self.independent_combat,
            observation: None,
            expanded,
            safe: vec![],
            suspended: std::rc::Rc::new(|| {
                FLOW.with(|f| {
                    let f = f.borrow();
                    (f.stream && !f.rows.is_empty()) || (f.rollout && f.failed)
                })
            }),
            end: None,
        }));
        if self.model.opening {
            for i in 0..2 {
                let n = opening::redraw_with_first(
                    &mut g,
                    PlayerId::from_index(i as u8),
                    seed,
                    opening::Plan::new(a.seats[i], &a.lists.starting()[i]),
                    first
                        .filter(|(seat, _)| *seat == i)
                        .map(|(_, redraw)| redraw),
                )?;
                mulligans[i] = n as u8;
                a.events[i].insert("mulligans", n as _);
            }
        }
        FLOW.with(|c| {
            let mut f = c.borrow_mut();
            f.full = self.full;
            f.expanded = expanded;
            f.mulligans = mulligans;
        });
        Ok((Duel::new(g), a))
    }
    fn opening(&self, seed: u64, seat: usize, sample: Option<(u64, u64)>) -> Result<Value, String> {
        if seat > 1 || !self.model.opening {
            return Err("invalid opening".into());
        }
        let (g, lists) = deal_format(seed, &self.decks, &self.fmt);
        let player = g.players[seat].id;
        let plan = opening::Plan::new(Seat::Network(&self.model), &lists.starting()[seat]);
        let mut names = g.players[seat]
            .hand
            .iter()
            .map(|&id| {
                g.object(id)
                    .map(|o| o.name.to_string())
                    .ok_or("missing card")
            })
            .collect::<Result<Vec<_>, _>>()?;
        names.sort();
        let Some((salt, horizon)) = sample else {
            return Ok(
                json!({"actor":seat,"hand":names,"redraw":opening::wants_redraw(&g,player,plan,true)}),
            );
        };
        if !(2..=16).contains(&horizon) {
            return Err("opening horizon".into());
        }
        let defs = self.decks.iter().flatten().map(|c| (c.name(), c)).collect();
        // Discard both unknown libraries and the opponent hand before deciding
        // either mulligan. All rollouts use an independent simulation seed.
        let mut world = coach::sample_prior(&g, &lists, &defs, seat, Rng(salt), 1., None, true)?;
        world.set_random_seed(salt ^ 0x9513_19c0_1543_912d);
        let mut branches = vec![];
        for redraw in [false, true] {
            let (d, a) = self.prepare(
                (world.clone(), lists.clone()),
                salt,
                2,
                Some((seat, redraw)),
            )?;
            let mut node = Node {
                d,
                a,
                segmented: false,
                cursor: None,
                prefix: vec![],
                row: Value::Null,
                skipped: 0,
                evidence: None,
                replay_as: None,
                owners: vec![],
                limited: true,
            };
            node.advance_to(None, 0, Some(horizon))?;
            branches.push(node.projection(seat as u8)?);
        }
        Ok(json!(branches))
    }
}
fn load(file: &str) -> Result<Value, String> {
    serde_json::from_slice(&std::fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}
fn print_json(row: &Value) -> Result<(), String> {
    let mut out = io::stdout().lock();
    writeln!(out, "{row}")
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())
}
fn run() -> Result<(), String> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args == ["opening-training"] {
        return opening_training::run();
    }
    let [mode, file, left, right, base, vocab, rest @ ..] = args.as_slice() else {
        return Err("actor (collect|serve) decks left right model vocab".into());
    };
    let corpus = load(file)?;
    let pair = [
        left.parse::<usize>().map_err(|e| e.to_string())?,
        right.parse::<usize>().map_err(|e| e.to_string())?,
    ];
    let fmt = corpus["decks"][pair[0]]["format"]
        .as_str()
        .ok_or("missing format")?
        .to_string();
    let boundaries = mode == "boundaries-policy-full125";
    let deltas = mode == "deltas-policy-full125";
    let active = mode == "active-policy-full125";
    let bulk = mode == "bulk-policy-full125";
    let train = bulk
        || active
        || boundaries
        || deltas
        || matches!(mode.as_str(), "collect" | "collect125" | "collect-full125");
    if pair.iter().any(|&i| {
        corpus["decks"][i]["format"] != fmt || (train && corpus["decks"][i]["split"] != "train")
    }) {
        return Err("wrong deck split or format".into());
    }
    catalog::register_dungeons()?;
    let decks = catalog::decks(&corpus, pair)?;
    ironsmith::game_loop::set_priority_analysis_bounded(true);
    ironsmith::game_loop::set_priority_analysis_bounded_proof_budget(0);
    let model = Model::load(base)?;
    let names: Vec<String> = serde_json::from_value(load(vocab)?).map_err(|e| e.to_string())?;
    FLOW.with(|f| {
        f.borrow_mut().names = names
            .into_iter()
            .enumerate()
            .map(|(i, n)| (n, 1 + i as u32))
            .collect()
    });
    if rest.len() > 1
        || !matches!(
            mode.as_str(),
            "collect"
                | "serve"
                | "collect125"
                | "serve125"
                | "mixed125"
                | "collect-full125"
                | "boundaries-policy-full125"
                | "deltas-policy-full125"
                | "active-policy-full125"
                | "bulk-policy-full125"
                | "serve-full125"
                | "mixed-full125"
                | "mixed-policy-full125"
                | "serve-policy-full125"
        )
    {
        return Err("bad arguments".into());
    }
    let rival = rest.first().map(|s| Model::load(s)).transpose()?;
    let setup = Setup {
        decks,
        fmt,
        model,
        rival,
        expanded: mode.ends_with("125"),
        mixed: mode.starts_with("mixed"),
        full: mode.ends_with("-full125"),
        independent_combat: mode.contains("-policy-"),
    };
    if !train {
        return serve(&setup);
    }
    // Active collection needs the same pipe for per-stage commands.
    // Release the input lock after reading a seed, before playing it.
    loop {
        let mut line = String::new();
        if io::stdin()
            .read_line(&mut line)
            .map_err(|e| e.to_string())?
            == 0
        {
            break;
        }
        let seed = line.trim_end().parse::<u64>().map_err(|e| e.to_string())?;
        let (d, mut a) = setup.start(seed, 2)?;
        if bulk || active || boundaries || deltas {
            // Offline teacher collection only. Keep both seat views of the
            // very same position used to score a censored sampled rollout.
            let mut node = Node {
                d,
                a,
                segmented: true,
                cursor: None,
                prefix: vec![],
                row: Value::Null,
                skipped: 0,
                evidence: None,
                replay_as: None,
                owners: vec![],
                limited: true,
            };
            if bulk {
                deltas::bulk(node, seed, pair)?;
                continue;
            }
            if active {
                deltas::active(node, seed, pair)?;
                continue;
            }
            if deltas {
                print_json(&deltas::collect(node, seed, pair))?;
                continue;
            }
            let mut turns = Vec::new();
            let result = (|| -> Result<Value, String> {
                loop {
                    let current = node.d.game.turn.turn_number;
                    node.advance_to(None, 0, Some(u64::from(current)))?;
                    if node.row["censored"] != true {
                        return Ok(node.row.clone());
                    }
                    let next = node.d.game.turn.turn_number;
                    if next <= current {
                        return Err("nonadvancing teacher".into());
                    }
                    let views = [node.projection(0)?, node.projection(1)?];
                    turns.push(json!({"turn":next,"x":[views[0]["x"],views[1]["x"]]}));
                }
            })()
            .unwrap_or_else(|e| json!({"error":e}));
            print_json(&json!({"seed":seed,"pair":pair,"turns":turns,"end":result}))?;
            continue;
        }
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            f.labels = true;
            f.rows.clear();
            f.skipped = 0
        });
        let result = duel::play((d.game, a.lists.clone()), &mut a);
        let (rows, skipped) = FLOW.with(|f| {
            let mut f = f.borrow_mut();
            (std::mem::take(&mut f.rows), f.skipped)
        });
        print_json(
            &json!({"seed":seed,"pair":pair,"rows":rows,"end":a.port.as_ref().and_then(|p|p.end).map(|(turn,life)|json!({"turn":turn,"life":life})),"winner":result.as_ref().ok(),"error":result.err(),"skipped":skipped}),
        )?
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}

// Each node owns a checkpoint immediately before the engine step and
// a short replay prefix for decisions inside the same priority loop.
#[derive(Clone)]
struct Node<'a> {
    d: Duel,
    a: Agent<'a>,
    segmented: bool,
    cursor: Option<Box<ironsmith::PriorityLoopState>>,
    prefix: Vec<usize>,
    row: Value,
    skipped: usize,
    evidence: Option<std::rc::Rc<coach::Evidence>>,
    replay_as: Option<usize>,
    owners: Vec<usize>,
    limited: bool,
}
// A sampled menu can pause at successive boundaries for a value check.
// The snapshot is separate from the live nodes and expires on the next command.
struct PendingPaths<'a> {
    salt: u64,
    actor: u8,
    turn: u64,
    depth: u64,
    completed: u64,
    branches: Vec<(Node<'a>, usize)>,
}

impl PendingPaths<'_> {
    fn advance(&mut self, salt: u64, until: u64) -> Result<Value, String> {
        if self.salt != salt {
            return Err("different path sample".into());
        }
        if until <= self.completed || until > self.depth {
            return Err("invalid path checkpoint".into());
        }
        let mut rows = Vec::new();
        for h in self.completed..until {
            let mut row = Vec::with_capacity(self.branches.len());
            for (child, work) in &mut self.branches {
                // The single-pass actor uses one counter per move across all turns.
                FLOW.with(|f| f.borrow_mut().rollout_work = *work);
                let result = if child.row.get("winner").is_some() {
                    Ok(())
                } else {
                    child.advance_part(None, 0, Some(self.turn + h))
                };
                *work = FLOW.with(|f| f.borrow().rollout_work);
                match result.and_then(|()| child.leaf(self.actor, true)) {
                    Ok(v) => row.push(v),
                    Err(e) => return Ok(json!({"boundaries":rows,"stopped":e})),
                }
            }
            rows.push(row);
            self.completed = h + 1;
        }
        let stopped = (until < self.depth).then_some("paused");
        Ok(json!({"boundaries":rows,"stopped":stopped}))
    }

    fn work(&self) -> Vec<usize> {
        self.branches.iter().map(|(_, work)| *work).collect()
    }
}

impl<'a> Node<'a> {
    fn advance(&mut self, choice: Option<usize>) -> Result<(), String> {
        self.advance_to(choice, 0, None)
    }
    fn advance_to(
        &mut self,
        choice: Option<usize>,
        seek: usize,
        through: Option<u64>,
    ) -> Result<(), String> {
        // Charge cumulative work only to simulated futures. No clock or
        // host-specific timeout can change the action in a real duel.
        if through.is_some() {
            FLOW.with(|f| f.borrow_mut().rollout_work = 0);
        }
        self.advance_part(choice, seek, through)
    }
    // Later boundaries of a single forecast share the first one's work cap.
    fn advance_part(
        &mut self,
        choice: Option<usize>,
        mut seek: usize,
        through: Option<u64>,
    ) -> Result<(), String> {
        if let Some(i) = choice {
            let n = self.row["x"]
                .as_str()
                .and_then(|s| s.get(8..10))
                .and_then(|s| usize::from_str_radix(s, 16).ok())
                .ok_or("no prompt")?;
            if i >= n {
                return Err("outside option mask".into());
            }
            self.prefix.push(i);
        }
        loop {
            if through.is_some_and(|t| u64::from(self.d.game.turn.turn_number) > t) {
                self.row = json!({"censored":true,"turn":self.d.game.turn.turn_number});
                return Ok(());
            }
            if self.d.game.turn.turn_number > 152 {
                return Err("turn cap".into());
            }
            if self.prefix.len() > 256 {
                return Err("overlong replay".into());
            }
            // Only interactive steps can stop inside the engine. A rollout
            // owns its fork and never needs to roll the step back.
            let checkpoint = through
                .is_none()
                .then(|| (self.d.clone(), self.a.clone(), self.cursor.clone()));
            let (d, a) = (&mut self.d, &mut self.a);
            // The turn runner and observation hooks advance only once for
            // the entire priority window, even across several resolutions.
            if self.cursor.is_none() {
                let g = &d.game;
                ramp::observe(a, g, g.turn.active_player);
                prison::observe(a, g);
                control::observe(a, g);
                storm::observe(a, g);
                burn::observe(a, g);
                faeries::observe(a, g);
                grave_plan::observe(a, g, g.turn.active_player);
                if matches!(
                    d.runner.state(),
                    ironsmith::TurnRunnerState::NextMain | ironsmith::TurnRunnerState::FirstMain
                ) {
                    a.planner.observe(g, &a.lists)
                }
                a.prompts.snapshot(g);
            }
            FLOW.with(|f| {
                let mut f = f.borrow_mut();
                f.stream = true;
                f.seek = seek;
                f.automatic.clear();
                f.owners.clear();
                f.replayed.clear();
                f.evidence = None;
                f.draw_history = Default::default();
                f.replay_as = self.replay_as.take();
                f.rollout = through.is_some();
                f.limited = self.limited;
                f.cursor = 0;
                f.rows.clear();
                f.failed = false;
                f.skipped = 0;
                f.prefix.clone_from(&self.prefix)
            });
            let outcome = if self.segmented {
                d.step_with_cursor(a, true, Some(&mut self.cursor))
            } else {
                d.step(a, true)
            };
            let (row, bad, skipped, exhausted) = FLOW.with(|f| {
                let mut f = f.borrow_mut();
                let exhausted = f.rollout && f.limited && f.rollout_work > 160;
                f.rollout = false;
                if let Some(script) = f.declaration.as_mut() {
                    script.active = false;
                }
                f.inspect_next = None;
                seek = std::mem::take(&mut f.seek);
                if f.replay_as.take().is_some() {
                    self.prefix.clone_from(&f.replayed);
                    if f.rows.is_empty() {
                        f.failed = true;
                    }
                }
                if !f.rows.is_empty() {
                    f.owners.pop();
                    self.owners.clone_from(&f.owners);
                }
                self.evidence = f.evidence.take().map(std::rc::Rc::new);
                self.prefix.append(&mut f.automatic);
                (
                    f.rows.pop(),
                    f.failed || f.cursor != f.prefix.len(),
                    f.skipped,
                    exhausted,
                )
            });
            if exhausted {
                return Err("rollout work limit".into());
            }
            if bad {
                return Err("prefix invalidated".into());
            }
            if let Some(v) = row {
                (self.d, self.a, self.cursor) = checkpoint.ok_or("unexpected rollout prompt")?;
                self.row = v;
                if self.cursor.is_some() {
                    self.row["after_resolution"] = json!(true);
                }
                return Ok(());
            }
            self.skipped += skipped;
            self.prefix.clear();
            if let Some(r) = outcome? {
                let winner = match r {
                    GameResult::Winner(p) => Some(p.index()),
                    GameResult::Draw => None,
                    _ => return Err("partial finish".into()),
                };
                let g = &self.d.game;
                self.row = json!({"winner":winner,"turn":g.turn.turn_number,"life":[g.players[0].life,g.players[1].life],"skipped":self.skipped});
                return Ok(());
            }
        }
    }
    // Return the acting seat's view at a common turn boundary, or a real
    // terminal. This method is available only on freshly sampled forks.
    fn forecast(&self, moves: &[usize], through: u64, opposed: bool) -> Result<Value, String> {
        if opposed && !self.limited {
            return Err("two views require a conditioned sample".into());
        }
        let actor = self.row["actor"].as_u64().ok_or("not a decision")? as u8;
        let turn = self.row["turn"].as_u64().ok_or("missing turn")?;
        if moves.is_empty() || moves.len() > 64 || through > 24 {
            return Err("invalid forecast budget".into());
        }
        let mut values = Vec::new();
        for &choice in moves {
            let mut child = self.clone();
            child.advance_to(Some(choice), 0, Some(turn + through))?;
            values.push(child.leaf(actor, opposed)?);
        }
        Ok(json!(values))
    }
    fn check_paths(
        &self,
        moves: &[usize],
        depth: u64,
        max_depth: u64,
    ) -> Result<(u8, u64), String> {
        let actor = self.row["actor"].as_u64().ok_or("not a decision")? as u8;
        let turn = self.row["turn"].as_u64().ok_or("no turn")?;
        if !self.limited
            || !(2..=12).contains(&moves.len())
            || !(1..=max_depth).contains(&depth)
            || self.row["base"].as_u64() != Some(moves[0] as u64)
            || moves
                .iter()
                .enumerate()
                .any(|(i, m)| moves[..i].contains(m))
        {
            return Err("invalid sampled paths".into());
        }
        Ok((actor, turn))
    }
    fn begin_paths(
        &self,
        moves: &[usize],
        depth: u64,
        salt: u64,
    ) -> Result<(PendingPaths<'a>, Value), String> {
        let (actor, turn) = self.check_paths(moves, depth, 9)?;
        if depth < 2 {
            return Err("missing deeper path".into());
        }
        let mut first = Vec::with_capacity(moves.len());
        let mut branches = Vec::with_capacity(moves.len());
        for &choice in moves {
            let mut child = self.clone();
            child.advance_to(Some(choice), 0, Some(turn))?;
            first.push(child.leaf(actor, true)?);
            let work = FLOW.with(|f| f.borrow().rollout_work);
            branches.push((child, work));
        }
        let paths = PendingPaths {
            salt,
            actor,
            turn,
            depth,
            completed: 1,
            branches,
        };
        let mut reply = json!({"boundaries":[first],"stopped":"paused"});
        if depth > 5 {
            reply["work"] = json!(paths.work());
        }
        Ok((paths, reply))
    }
    // Project both sampled seats once per turn without restarting a longer
    // forecast from the original decision. Keep only complete common depths.
    fn paths(&self, moves: &[usize], depth: u64) -> Result<Value, String> {
        let (actor, turn) = self.check_paths(moves, depth, 5)?;
        let mut rows = vec![Vec::with_capacity(moves.len()); depth as usize];
        let mut error = None;
        for &choice in moves {
            let mut child = self.clone();
            for h in 0..rows.len() {
                let through = Some(turn + h as u64);
                let state = if h == 0 {
                    child.advance_to(Some(choice), 0, through)
                } else if child.row.get("winner").is_some() {
                    Ok(())
                } else {
                    child.advance_part(None, 0, through)
                };
                match state.and_then(|()| child.leaf(actor, true)) {
                    Ok(v) => rows[h].push(v),
                    Err(e) if h == 0 => return Err(e),
                    Err(e) => {
                        rows.truncate(h);
                        error = Some(e);
                        break;
                    }
                }
            }
        }
        Ok(json!({"boundaries":rows,"stopped":error}))
    }
    // Use one conditioned sample for both arms. Give each turn a separate
    // work allowance, and report only actual results, never estimated wins.
    fn endings(&self, moves: &[usize], turns: u64) -> Result<Value, String> {
        if !self.limited
            || moves.len() != 2
            || moves[0] == moves[1]
            || !(1..=40).contains(&turns)
            || self.row["base"].as_u64() != Some(moves[0] as u64)
        {
            return Err("invalid sampled duel".into());
        }
        let mut outcomes = Vec::new();
        for &choice in moves {
            let mut child = self.clone();
            for offset in 0..turns {
                let turn = u64::from(child.d.game.turn.turn_number);
                child.advance_to((offset == 0).then_some(choice), 0, Some(turn))?;
                if child.row.get("winner").is_some() {
                    break;
                }
                if child.row["censored"] != true
                    || !child.prefix.is_empty()
                    || u64::from(child.d.game.turn.turn_number) <= turn
                {
                    return Err("incomplete sampled turn".into());
                }
            }
            if child.row.get("winner").is_none() {
                return Err("unfinished sampled duel".into());
            }
            outcomes.push(child.row);
        }
        Ok(json!(outcomes))
    }
    // Compare a spell or combat choice together with its next decision.
    // A second action is replayable only within this same engine step,
    // before any opposing menu, and through the ordinary decision hook.
    fn lines(
        &self,
        moves: &[usize],
        through: u64,
        width: usize,
        include_base: bool,
        opposed: bool,
    ) -> Result<Value, String> {
        let actor = self.row["actor"].as_u64().ok_or("not a decision")? as u8;
        let turn = self.row["turn"].as_u64().ok_or("no turn")?;
        if moves.is_empty() || moves.len() > 12 || through > 6 || width > 8 {
            return Err("invalid line budget".into());
        }
        let mut arms = Vec::new();
        for (index, &choice) in moves.iter().enumerate() {
            FLOW.with(|f| {
                let mut f = f.borrow_mut();
                f.inspect_next =
                    ((include_base || index != 0) && width > 0).then_some(actor as usize);
                f.follow = None;
            });
            let mut child = self.clone();
            let result = child.advance_to(Some(choice), 0, Some(turn + through));
            let follow = FLOW.with(|f| {
                let mut f = f.borrow_mut();
                f.inspect_next = None;
                f.follow.take()
            });
            result?;
            let mut states = vec![child.leaf(actor, opposed)?];
            let mut picks = vec![];
            if let Some(ref row) = follow
                && matches!(
                    row["ask"].as_str(),
                    Some(
                        "May"
                            | "ChooseModes"
                            | "ChooseTarget"
                            | "DeclareAttackers"
                            | "DeclareBlockers"
                    )
                )
            {
                let count = row["x"]
                    .as_str()
                    .and_then(|x| x.get(8..10))
                    .and_then(|x| usize::from_str_radix(x, 16).ok())
                    .ok_or("missing follow-up")?;
                for second in (0..count).filter(|&i| row["base"] != i).take(width) {
                    let mut path = self.clone();
                    path.prefix.push(choice);
                    path.row = row.clone();
                    if path
                        .advance_to(Some(second), 0, Some(turn + through))
                        .is_ok()
                        && let Ok(state) = path.leaf(actor, opposed)
                    {
                        states.push(state);
                        picks.push(second);
                    }
                }
            }
            let view = if picks.is_empty() { None } else { follow };
            arms.push(json!({"states":states,"picks":picks,"next":view}));
        }
        Ok(json!(arms))
    }
    fn leaf(&self, actor: u8, opposed: bool) -> Result<Value, String> {
        if opposed && !self.limited {
            return Err("two views require a conditioned sample".into());
        }
        let mut view = self.projection(actor)?;
        if opposed && self.row["censored"] == true {
            // Both perspectives must come from the same sampled position.
            view["sampled_opponent"] = self.projection(actor ^ 1)?;
        }
        Ok(view)
    }
    fn projection(&self, actor: u8) -> Result<Value, String> {
        self.projection_into(actor, None)
    }
    fn projection_into(
        &self,
        actor: u8,
        blobs: Option<&mut Vec<Vec<u8>>>,
    ) -> Result<Value, String> {
        if self.row["censored"] == true {
            let v = FLOW
                .with(|f| {
                    let f = f.borrow();
                    view::encode_into(
                        &self.d.game,
                        &self.a.lists,
                        PlayerId::from_index(actor),
                        None,
                        &[port::Item::Pass],
                        &f.names,
                        false,
                        Some(f.mulligans),
                        None,
                        f.full,
                        blobs,
                    )
                })
                .ok_or("no forecast observation")?;
            Ok(v)
        } else {
            Ok(self.row.clone())
        }
    }
    fn world(
        &self,
        setup: &Setup,
        salt: u64,
        weights: &Value,
        condition: bool,
    ) -> Result<Self, String> {
        let actor = self.row["actor"].as_u64().ok_or("no actor")? as usize;
        if condition && self.prefix.len() > 40 {
            return Err("long priority window".into());
        }
        let g = &self.d.game;
        let respect = setup.full && self.a.port.as_ref().is_some_and(|x| x.expanded[actor]);
        if !respect && g.hand_revealed_by_effect(g.players[1 - actor].id) {
            return Err("revealed hand".into());
        }
        let defs = setup
            .decks
            .iter()
            .flatten()
            .map(|c| (c.name(), c))
            .collect();
        let mut prior = BTreeMap::new();
        if let Some(obj) = weights.as_object() {
            for (name, x) in obj {
                let v = x.as_f64().ok_or("bad prior")?;
                if !(0.0..=20.).contains(&v) {
                    return Err("bad prior".into());
                }
                prior.insert(name.clone(), v as f32);
            }
        }
        let mut fork = self.clone();
        let evidence = if condition {
            fork.replay_as = Some(actor);
            if self.prefix.len() != self.owners.len() {
                return Err("incomplete decision history".into());
            }
            fork.prefix = self
                .prefix
                .iter()
                .zip(&self.owners)
                .filter_map(|(&i, &p)| (actor == p).then_some(i))
                .collect();
            Some(self.evidence.as_deref().ok_or("no public evidence")?)
        } else {
            None
        };
        fork.d.game = coach::sample_visible(
            g,
            &self.a.lists,
            &defs,
            actor,
            Rng(salt),
            1.,
            Some(&prior),
            respect,
            evidence,
        )?;
        if condition {
            // Also replace future random effects, independently of the live duel.
            fork.limited = true;
            fork.d.game.set_random_seed(salt ^ 0x9513_19c0_1543_912d);
        }
        fork.advance(None)?;
        if fork.row["x"] != self.row["x"] || fork.row["actor"] != self.row["actor"] {
            return Err("sample changed observation".into());
        }
        Ok(fork)
    }
}
fn serve(setup: &Setup) -> Result<(), String> {
    let mut nodes = Vec::<Node<'_>>::new();
    let mut pending: Option<PendingPaths<'_>> = None;
    loop {
        let mut raw = String::new();
        if io::stdin().read_line(&mut raw).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let req: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let index = |n: usize| req[n].as_u64().ok_or("missing argument");
        let answer = (|| -> Result<Value, String> {
            let previous = pending.take();
            let cmd = req[0].as_str().ok_or("missing command")?;
            if cmd == "path_finish" || cmd == "path_until" {
                let mut paths = previous.ok_or("no pending path")?;
                let until = if cmd == "path_until" {
                    index(2)?
                } else {
                    paths.depth
                };
                let mut reply = paths.advance(index(1)?, until)?;
                if paths.depth > 5 {
                    reply["work"] = json!(paths.work());
                }
                if reply["stopped"] == "paused" {
                    pending = Some(paths);
                }
                return Ok(reply);
            }
            drop(previous);
            let (next, commit) = match cmd {
                "opening" | "opening_sample" => {
                    if !nodes.is_empty() {
                        return Err("not pregame".into());
                    }
                    let sample = if cmd == "opening_sample" {
                        Some((index(3)?, index(4)?))
                    } else {
                        None
                    };
                    return setup.opening(index(1)?, index(2)? as usize, sample);
                }
                "start" | "start_segments" | "seek" | "start_opening" => {
                    let seed = index(1)?;
                    let (d, a) = if cmd == "start_opening" {
                        let seat = index(2)? as usize;
                        if seat > 1 || !nodes.is_empty() {
                            return Err("invalid opening override".into());
                        }
                        let redraw = req[3].as_bool().ok_or("missing redraw")?;
                        setup.prepare(
                            deal_format(seed, &setup.decks, &setup.fmt),
                            seed,
                            2,
                            Some((seat, redraw)),
                        )?
                    } else {
                        setup.start(seed, req[2].as_u64().unwrap_or(2) as usize)?
                    };
                    let mut node = Node {
                        d,
                        a,
                        segmented: cmd == "start_segments",
                        cursor: None,
                        prefix: vec![],
                        row: Value::Null,
                        skipped: 0,
                        evidence: None,
                        replay_as: None,
                        owners: vec![],
                        limited: false,
                    };
                    let seek = if cmd == "seek" { index(3)? as usize } else { 0 };
                    node.advance_to(None, seek, None)?;
                    (node, true)
                }
                "beam" => {
                    let root = nodes.first().ok_or("not started")?;
                    let paths =
                        serde_json::from_value(req[2].clone()).map_err(|_| "invalid beam paths")?;
                    let fork = root.world(setup, index(1)?, &req[4], true)?;
                    if fork.row["base"] != root.row["base"] {
                        return Err("changed teacher".into());
                    }
                    return fork.beam(paths, index(3)?);
                }
                "formation" => {
                    let root = nodes.first().ok_or("not started")?;
                    let fork = root.world(setup, index(1)?, &req[3], true)?;
                    if fork.row["base"] != root.row["base"] {
                        return Err("changed teacher".into());
                    }
                    return fork.formation(index(2)?);
                }
                "forecast" | "conditioned" | "lines" | "opposed" | "reserve" | "relay"
                | "endings" | "paths" | "path_begin" => {
                    let root = nodes.first().ok_or("not started")?;
                    let choices = req[2]
                        .as_array()
                        .ok_or("missing moves")?
                        .iter()
                        .map(|i| i.as_u64().map(|n| n as usize).ok_or("bad move"))
                        .collect::<Result<Vec<_>, _>>()?;
                    let fork = root.world(setup, index(1)?, &req[4], cmd != "forecast")?;
                    if fork.row["base"] != root.row["base"] {
                        return Err("changed teacher".into());
                    }
                    if cmd == "endings" {
                        return fork.endings(&choices, index(3)?);
                    }
                    if cmd == "paths" {
                        return fork.paths(&choices, index(3)?);
                    }
                    if cmd == "path_begin" {
                        let (paths, first) = fork.begin_paths(&choices, index(3)?, index(1)?)?;
                        pending = Some(paths);
                        return Ok(first);
                    }
                    if cmd == "relay" {
                        return fork.relay(&choices, index(3)?, index(5)? as usize);
                    }
                    if cmd == "reserve" {
                        let defer = req
                            .get(5)
                            .map(|names| {
                                serde_json::from_value(names.clone())
                                    .map_err(|_| "invalid timing list")
                            })
                            .transpose()?;
                        return fork.reserve(&choices, index(3)?, defer);
                    }
                    if cmd == "lines" {
                        return fork.lines(
                            &choices,
                            index(3)?,
                            index(5)? as usize,
                            req[6].as_bool().unwrap_or(false),
                            req[7].as_bool().unwrap_or(false),
                        );
                    }
                    return fork.forecast(&choices, index(3)?, cmd == "opposed");
                }
                "roll" | "roll_save" => {
                    let ix = index(2)? as usize;
                    if ix == 0 {
                        return Err("cannot roll actual hidden state".into());
                    }
                    let mut next = nodes.get(ix).ok_or("stale node")?.clone();
                    let turn = next.row["turn"].as_u64().ok_or("no prompt")?;
                    let horizon = index(3)?.min(152);
                    next.advance_to(Some(index(1)? as usize), 0, Some(turn + horizon))?;
                    if cmd == "roll" || next.row["censored"] != true {
                        return Ok(next.row);
                    }
                    (next, false)
                }
                "resume" => {
                    let ix = index(1)? as usize;
                    let extra = index(2)?;
                    if ix == 0 || !(1..=152).contains(&extra) {
                        return Err("invalid sampled continuation".into());
                    }
                    let mut next = nodes.get(ix).ok_or("stale node")?.clone();
                    if next.row["censored"] != true || !next.prefix.is_empty() {
                        return Err("not a rollout checkpoint".into());
                    }
                    // A checkpoint sits at the first step *after* the last allowed turn.
                    let turn = next.row["turn"].as_u64().ok_or("missing turn")?;
                    next.advance_to(None, 0, Some(turn + extra - 1))?;
                    if next.row["censored"] != true {
                        return Ok(next.row);
                    }
                    (next, false)
                }
                "world" => (
                    nodes
                        .first()
                        .ok_or("not started")?
                        .world(setup, index(1)?, &req[2], false)?,
                    false,
                ),
                "finish" | "watch" => {
                    let mut next = nodes.first().ok_or("not started")?.clone();
                    let choice = index(1)? as usize;
                    FLOW.with(|f| {
                        let mut f = f.borrow_mut();
                        f.live = true;
                        f.watch = cmd == "watch";
                    });
                    let result = next.advance(Some(choice));
                    FLOW.with(|f| {
                        let mut f = f.borrow_mut();
                        f.live = false;
                        f.watch = false;
                    });
                    result?;
                    (next, true)
                }
                "play" | "branch" => {
                    let ix = if cmd == "play" { 0 } else { index(2)? as usize };
                    if cmd == "branch" && ix == 0 {
                        return Err("cannot search actual hidden state".into());
                    }
                    let mut next = nodes.get(ix).ok_or("stale node")?.clone();
                    next.advance(Some(index(1)? as usize))?;
                    (next, cmd == "play")
                }
                _ => return Err("unknown command".into()),
            };
            if commit {
                nodes.clear()
            }
            if nodes.len() >= 256 {
                return Err("node cap".into());
            }
            let id = nodes.len();
            let mut row = next.row.clone();
            row["node"] = json!(id);
            nodes.push(next);
            Ok(row)
        })()
        .unwrap_or_else(|e| json!({"error":e}));
        print_json(&answer)?
    }
    Ok(())
}
