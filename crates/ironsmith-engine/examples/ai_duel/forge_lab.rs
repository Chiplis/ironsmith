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

const HELP: &str = "usage: ai_duel forge-teacher (record DECKS GAMES FIRST_SEED [PROFILE] | dagger DECKS GAMES FIRST_SEED POLICY.json [--explore])";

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
    Ok(([build(true), build(false)], name != "basic"))
}

// Forge needs each seat's deck for mulligans and library searches.
fn register(agent: &mut Agent, seed: u64, decks: &[Vec<CardDefinition>; 2]) {
    for seat in 0..2 {
        agent.forge[seat].register_deck(&decks[(seed & 1) as usize ^ seat]);
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    let [mode, set, games, first, rest @ ..] = args else {
        return Err(HELP.into());
    };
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
            model = Model::load(path)?;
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
        register(&mut agent, seed, &decks);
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
