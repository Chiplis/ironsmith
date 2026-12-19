//! Forge as a teacher for the duel policy.
//!
//! `forge-teacher record DECKS GAMES FIRST_SEED [PROFILE]` plays Forge against
//! Forge and writes the policy's menus with Forge's choices as labels.
//! `forge-teacher dagger DECKS GAMES FIRST_SEED POLICY.json` lets the policy
//! play both seats while Forge labels every scored decision it reaches
//! (DAgger), keeping the policy's own move as "played" for outcome training.
//! DECKS is one of basic, spells, mechanics, advanced, extended, interactive.
//! Every sample carries its decision source, so the trainer can drop or
//! down-weight choices Forge itself did not make.
use super::*;
use std::io::{self, Write};

pub const SCHEMA_SUFFIX: &str = "forge-teacher-v1";

const HELP: &str = "usage: ai_duel forge-teacher (record DECKS GAMES FIRST_SEED [PROFILE] | dagger DECKS GAMES FIRST_SEED POLICY.json [--explore] | bench DECKS PAIRS FIRST_SEED PLAYER RIVAL) where a player is v115, forge, forge-cautious, forge-reckless, forge-experimental or v115[:POLICY.json] (Forge-trained base weights) with any of +combat +targets +priority +choices handed to Forge; dagger and record accept v115:POLICY.json too";

// The bundled direct pilot, assembled exactly as inference.rs does for
// "v115", the base that Guide Long departs from on 0.3% of its prompts.
pub fn v115_json() -> Result<serde_json::Value, String> {
    let read = |bytes: &[u8]| serde_json::from_slice::<serde_json::Value>(bytes).map_err(|e| e.to_string());
    let mut data = read(include_bytes!("../../../ironsmith-duel-ai/duel-v18.json"))?;
    data["planner"] = read(include_bytes!("../../../ironsmith-duel-ai/duel-v24-planner.json"))?;
    let patch = read(include_bytes!("../../../ironsmith-duel-ai/duel-v27-pilot.json"))?;
    for key in ["opening", "impact", "sequences", "outcome_version"] {
        data[key] = patch[key].clone();
    }
    let patch = read(include_bytes!("../../../ironsmith-duel-ai/duel-v73-study.json"))?;
    for key in [
        "grave_plan", "outcome_version", "ramp", "pitch", "prison", "wildfire", "control",
        "storm", "burn", "faeries",
    ] {
        data[key] = patch.get(key).ok_or(format!("missing study field {key}"))?.clone();
    }
    let patch = read(include_bytes!("../../../ironsmith-duel-ai/duel-v84-study.json"))?;
    for key in ["combo", "opening", "outcome_version", "redraw_value", "venture"] {
        data[key] = patch.get(key).ok_or(format!("missing v84 field {key}"))?.clone();
    }
    let patch = read(include_bytes!("../../../ironsmith-duel-ai/duel-v115-direct.json"))?;
    data["removal"] = patch["removal"].clone();
    for key in ["schema", "direct", "allocation", "blend", "checks", "value", "joint", "joint_checks"] {
        data["planner"][key] = patch["planner"]
            .get(key)
            .ok_or(format!("missing v115 field {key}"))?
            .clone();
    }
    Ok(data)
}

// v115, optionally with its base row policy replaced by a trained export.
pub fn v115_model(base: Option<&str>) -> Result<Model, String> {
    let mut data = v115_json()?;
    if let Some(path) = base {
        let policy: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?)
                .map_err(|e| e.to_string())?;
        // A whole model from train_joint: use it as is, but keep the
        // bundled pilot's direct (zero-simulation) joint decisions.
        if policy.get("planner").is_some() {
            let mut model = policy;
            model["planner"]["simulations"] = serde_json::json!(0);
            return Model::parse(&model);
        }
        if policy["schema"] != data["schema"] {
            return Err(format!("{path}: expected a {} policy", data["schema"]));
        }
        for key in ["input", "bias", "output", "checks"] {
            data[key] = policy[key].clone();
        }
    }
    Model::parse(&data)
}

enum Player {
    // A Forge profile, optionally with its simulation search.
    Forge(forge::Profile, bool),
    // The model, the decision kinds it hands to Forge, and its search budget.
    Network(Box<Model>, u8, usize),
}

// v115[:POLICY.json][+combat][+targets][+priority][+choices]
fn player(spec: &str) -> Result<Player, String> {
    // v115@N searches N simulations per root, like the "strong" and
    // "expert" difficulties; the bundled pilot uses 0.
    let (spec, budget) = match spec.split_once('@') {
        Some((head, n)) => (head, n.parse::<usize>().map_err(|_| format!("bad budget in {spec}"))?),
        None => (spec, 0),
    };
    let mut parts = spec.split('+');
    let base = parts.next().unwrap_or_default();
    let mut mask = 0;
    for part in parts {
        mask |= match part {
            "combat" => crate::agent::DELEGATE_COMBAT,
            "targets" => crate::agent::DELEGATE_TARGETS,
            "priority" => crate::agent::DELEGATE_PRIORITY,
            "choices" => crate::agent::DELEGATE_CHOICES,
            _ => return Err(format!("unknown delegated kind {part}\n{HELP}")),
        };
    }
    if base == "v115" {
        return Ok(Player::Network(Box::new(v115_model(None)?), mask, budget));
    }
    if let Some(path) = base.strip_prefix("v115:") {
        return Ok(Player::Network(Box::new(v115_model(Some(path))?), mask, budget));
    }
    if mask != 0 {
        return Err("only v115 players can delegate to Forge".into());
    }
    let simulate = spec == "forge-simulation";
    forge::Profile::parse(if simulate { "forge" } else { spec })
        .map(|p| Player::Forge(p, simulate))
        .ok_or_else(|| format!("unknown player {spec}\n{HELP}"))
}

fn seat(p: &Player) -> Seat<'_> {
    match p {
        Player::Forge(profile, _) => Seat::Forge(*profile),
        Player::Network(model, _, _) => Seat::Network(model),
    }
}

fn delegate(p: &Player) -> u8 {
    match p {
        Player::Network(_, mask, _) => *mask,
        Player::Forge(..) => 0,
    }
}

fn budget(p: &Player) -> usize {
    match p {
        Player::Network(_, _, n) => *n,
        Player::Forge(..) => 0,
    }
}

// The bundled pilots run the planner with a zero search budget, which
// enables the joint transformer. Match that for every network seat.
fn configure(agent: &mut Agent, seed: u64, decks: &[Vec<CardDefinition>; 2]) {
    register(agent, seed, decks);
    if agent.seats.iter().any(|s| matches!(s, Seat::Network(_))) {
        agent.planner.budget = Some(0);
    }
}

fn bench(set: &str, pairs: u64, first: u64, a: &str, b: &str) -> Result<(), String> {
    let (decks, spells) = decks(set)?;
    let (a, b) = (player(a)?, player(b)?);
    let mut points = 0u64;
    let mut games = vec![];
    let mut errors = 0;
    let mut events = std::collections::BTreeMap::new();
    for seed in first..first + pairs {
        for candidate in 0..2 {
            let mut seats = [seat(&b), seat(&b)];
            seats[candidate] = seat(&a);
            let mut agent = Agent::new(seats, seed, false);
            agent.spells = spells;
            agent.forge_delegate = [delegate(&b); 2];
            agent.forge_delegate[candidate] = delegate(&a);
            configure(&mut agent, seed, &decks);
            agent.planner.seat_budget = [Some(budget(&b)); 2];
            agent.planner.seat_budget[candidate] = Some(budget(&a));
            for (i, p) in [(candidate, &a), (1 - candidate, &b)] {
                if matches!(p, Player::Forge(_, true)) {
                    agent.forge[i].set_simulation(&decks[(seed & 1) as usize ^ i]);
                }
            }
            if agent.planner.seat_budget.iter().any(|b| b.is_some_and(|n| n > 0)) {
                agent.planner.load([&decks[0], &decks[1]]);
            }
            let result = duel::play(deal(seed, &decks), &mut agent);
            for (&key, &n) in &agent.events[candidate] {
                *events.entry(key).or_insert(0u64) += n as u64;
            }
            match result {
                Ok(winner) => {
                    let p = match winner {
                        None => 1,
                        Some(w) if w == candidate => 2,
                        _ => 0,
                    };
                    points += p;
                    games.push(serde_json::json!([seed, candidate, winner]));
                }
                Err(e) => {
                    errors += 1;
                    games.push(serde_json::json!([seed, candidate, e]));
                }
            }
        }
    }
    let played = 2 * pairs - errors;
    let report = serde_json::json!({
        "decks": set, "pairs": pairs, "first_seed": first, "errors": errors,
        "score": if played > 0 { points as f64 / (2 * played) as f64 } else { 0.0 },
        "half_points": points, "candidate_events": events, "games": games,
    });
    println!("{report}");
    Ok(())
}

fn decks(name: &str) -> Result<([Vec<CardDefinition>; 2], bool), String> {
    let build: fn(bool) -> Vec<CardDefinition> = match name {
        "basic" => deck,
        "spells" => spell_deck,
        "mechanics" => mechanics::deck,
        "advanced" => advanced::deck,
        "extended" => advanced::extended,
        "interactive" => interaction::deck,
        _ => return Err(format!("unknown deck set {name}\n{HELP}")),
    };
    // The bundled opponent always plays with spell features enabled.
    Ok(([build(true), build(false)], true))
}

// Forge needs each seat's deck for mulligans and library searches.
fn register(agent: &mut Agent, seed: u64, decks: &[Vec<CardDefinition>; 2]) {
    for seat in 0..2 {
        agent.forge[seat].register_deck(&decks[(seed & 1) as usize ^ seat]);
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    if let [mode, path] = args
        && mode == "export-v115"
    {
        return std::fs::write(path, v115_json()?.to_string()).map_err(|e| e.to_string());
    }
    let [mode, set, games, first, rest @ ..] = args else {
        return Err(HELP.into());
    };
    if mode == "bench" {
        let [a, b] = rest else { return Err(HELP.into()) };
        return bench(
            set,
            games.parse().map_err(|_| HELP)?,
            first.parse().map_err(|_| HELP)?,
            a,
            b,
        );
    }
    let (decks, spells) = decks(set)?;
    let n = games.parse::<u64>().map_err(|_| HELP)?;
    let first = first.parse::<u64>().map_err(|_| HELP)?;
    let schema = if spells {
        policy::SPELL_SCHEMA
    } else {
        policy::SCHEMA
    };
    let model;
    let (seats, teacher, explore) = match (mode.as_str(), rest) {
        ("record", []) => ([Seat::Forge(forge::Profile::Default); 2], false, false),
        ("record", [profile]) => {
            let profile = forge::Profile::parse(profile)
                .ok_or_else(|| format!("unknown Forge profile {profile}"))?;
            ([Seat::Forge(profile); 2], false, false)
        }
        ("dagger", [path, flags @ ..]) if flags.iter().all(|f| f == "--explore") => {
            model = match path.strip_prefix("v115:") {
                Some(base) => v115_model(Some(base))?,
                None if path == "v115" => v115_model(None)?,
                None => Model::load(path)?,
            };
            if spells && !model.supports_spells() {
                return Err(format!("{path}: these decks need a spell-trained policy"));
            }
            ([Seat::Network(&model); 2], true, !flags.is_empty())
        }
        _ => return Err(HELP.into()),
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut unlabelled = 0u64;
    for seed in first..first + n {
        let mut agent = Agent::new(seats, seed, !teacher);
        agent.spells = spells;
        agent.forge_teacher = teacher;
        agent.self_play = explore;
        configure(&mut agent, seed, &decks);
        let winner = duel::play(deal(seed, &decks), &mut agent)
            .map_err(|e| format!("seed {seed}: {e}"))?;
        unlabelled += agent
            .forge_decisions
            .iter()
            .filter(|d| d.origin != forge::Origin::Forge)
            .count() as u64;
        let record = serde_json::json!({
            "schema": schema, "teacher": SCHEMA_SUFFIX, "mode": mode, "decks": set,
            "seed": seed, "winner": winner, "samples": agent.samples,
            "starting_decks": agent.lists.starting(),
        });
        writeln!(out, "{record}").map_err(|e| e.to_string())?;
    }
    eprintln!("decisions not made by Forge (fallback, harness or trial): {unlabelled}");
    out.flush().map_err(|e| e.to_string())
}
