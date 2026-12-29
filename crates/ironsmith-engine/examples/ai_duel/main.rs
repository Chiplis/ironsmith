//! Small, deterministic training environment for an IronSmith DecisionMaker.
//! See README.md for the deliberately restricted decks and training commands.
include!("shared.rs");

// Keep the native benchmark opponent frozen at UI build 11.
const GUIDE_WEIGHTS: &[u8] = include_bytes!("../../../ironsmith-duel-ai/guide-long.bin");
const READER_WEIGHTS: &[u8] = include_bytes!("../../../ironsmith-duel-ai/reader.bin");
const CARD_WEIGHTS: &[u8] = include_bytes!("cantrip/ace-value.json");

#[path = "cantrip/guide.rs"]
mod guide;
#[path = "cantrip/guide_value.rs"]
mod guide_value;
mod head_to_head;
mod self_play;
mod academy_lab;
mod belief;
mod catalog;
mod defense_lab;
mod forge_lab;
mod horizon_lab;
mod unified_lab;
use duel::play;
use policy::{SCHEMA, SPELL_SCHEMA};
use serde_json::json;
use std::io::{self, Write};

fn run() -> Result<(), String> {
    const HELP: &str = "usage: ai_duel (catalog|strategy|coach|search-arena|search-deep) DECKS.json LEFT_IDX RIGHT_IDX BASELINE.json CANDIDATE.json | ai_duel encode | ai_duel --interactive describe | ai_duel curriculum [--air] COUNT FIRST_SEED [WEIGHTS.json] | ai_duel [--spells|--mechanics|--advanced|--extended|--interactive] (practice GAMES FIRST_SEED V10.json | audit GAMES FIRST_SEED STUDENT.json | observe GAMES FIRST_SEED POLICY.json | learn GAMES FIRST_SEED POLICY.json | record GAMES FIRST_SEED | selfplay GAMES FIRST_SEED MODEL.json | expert GAMES FIRST_SEED BUNDLE.json | menus GAMES FIRST_SEED POLICY.json | plan-expert GAMES FIRST_SEED BUNDLE.json | arena PAIRS FIRST_SEED MODEL.json [teacher|forge|random|MODEL.json])";
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|v| v == "belief-play") {
        return self_play::run(&args[1..]);
    }
    if args.first().is_some_and(|v| v == "card-texts") {
        return head_to_head::card_texts(&args[1..]);
    }
    if args.first().is_some_and(|v| v == "head-to-head") {
        return head_to_head::run(&args[1..]);
    }
    if args.first().is_some_and(|v| v == "defense") {
        return defense_lab::run(&args[1..]);
    }
    if args.first().is_some_and(|v| v == "forge-teacher") {
        return forge_lab::run(&args[1..]);
    }
    if args.first().is_some_and(|v| v == "unified") {
        return unified_lab::run(&args[1..]);
    }
    if args.first().is_some_and(|v| v == "horizon") {
        return horizon_lab::run(&args[1..]);
    }
    if args.first().is_some_and(|v| v == "academy") {
        return academy_lab::run(&args[1..]);
    }
    if matches!(
        args.first().map(String::as_str),
        Some(
            "positions"
                | "burn-probe"
                | "impact"
                | "belief"
                | "positions-alt"
                | "spell-worlds"
                | "tournament"
                | "defense-data"
                | "unified-data"
                | "opening-features"
                | "opening-fit"
                | "contrast"
                | "catalog"
                | "strategy"
                | "coach"
                | "search-arena"
                | "search-deep"
        )
    ) {
        return catalog::run(&args[1..], &args[0]);
    }
    if let [cmd, file, policy] = args.as_slice()
        && cmd == "human-openers"
    {
        let input = serde_json::from_slice(&std::fs::read(file).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let model = Model::load(policy)?;
        return opening::human_probe(
            &input,
            &model,
            io::BufWriter::new(io::stdout().lock()),
            |name, text| {
                let def =
                    ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false)
                        .map_err(|e| e.to_string())?;
                if ironsmith::cards::generated_definition_has_unimplemented_content(&def) {
                    return Err(format!("incomplete {name}"));
                }
                Ok(def)
            },
        );
    }
    if args.first().is_some_and(|arg| arg == "openings") {
        return catalog::opening_sample(&args[1..]);
    }
    if args.first().is_some_and(|s| s == "probe-openers") {
        return catalog::probe_openers(&args[1..]);
    }
    if let [cmd, file] = args.as_slice()
        && cmd == "land-rows"
    {
        return catalog::land_rows(file);
    }
    if args == ["encode"] {
        return catalog::encode();
    }
    if args.first().is_some_and(|a| a == "curriculum") {
        return curriculum::run(&args[1..]);
    }
    let interactive = args.first().is_some_and(|a| a == "--interactive");
    let extended = interactive || args.first().is_some_and(|a| a == "--extended");
    let advanced = extended || args.first().is_some_and(|a| a == "--advanced");
    let mixed = advanced || args.first().is_some_and(|a| a == "--mechanics");
    let spells = mixed || args.first().is_some_and(|a| a == "--spells");
    let args = &args[spells as usize..];
    if interactive && args == ["describe"] {
        let lists = interaction::Lists::new([&interaction::deck(true), &interaction::deck(false)]);
        let mut out = io::BufWriter::new(io::stdout().lock());
        for seat in 0..2 {
            for (name, copies, features) in lists.profiles(seat) {
                writeln!(out,"{}",json!({"schema":cards::SCHEMA,"seat":seat,"name":name,"copies":copies,"features":features})).map_err(|e|e.to_string())?;
            }
        }
        return out.flush().map_err(|e| e.to_string());
    }
    let practice = args.first().is_some_and(|a| a == "practice");
    if practice && !interactive {
        return Err("practice requires --interactive".into());
    }
    let audit = args.first().is_some_and(|a| a == "audit");
    let observe = args.first().is_some_and(|a| a == "observe");
    let learn = observe || args.first().is_some_and(|a| a == "learn");
    let menus = args.first().is_some_and(|a| a == "menus");
    let plan_expert = args.first().is_some_and(|a| a == "plan-expert");
    let expert = plan_expert || args.first().is_some_and(|a| a == "expert");
    let load = |path: &str| {
        let model = Model::load(path)?;
        if spells && !model.supports_spells() {
            return Err(format!("{path}: --spells requires a spell-trained policy"));
        }
        Ok::<_, String>(model)
    };
    let (count, first, arena, selfplay) = match args {
        [mode, n, start] if mode == "record" => (n, start, None, None),
        [mode, n, start, path]
            if mode == "selfplay" || expert || menus || learn || audit || practice =>
        {
            (n, start, None, Some(path))
        }
        [mode, n, start, path, opponents @ ..] if mode == "arena" && opponents.len() <= 1 => (
            n,
            start,
            Some((
                path,
                opponents.first().map(String::as_str).unwrap_or("teacher"),
            )),
            None,
        ),
        _ => return Err(HELP.into()),
    };
    let n = count.parse::<u64>().map_err(|_| HELP)?;
    let first = first.parse::<u64>().map_err(|_| HELP)?;
    let end = first
        .checked_add(n)
        .filter(|_| n > 0 && n <= u64::MAX / 2)
        .ok_or(HELP)?;
    if mixed && arena.is_none() && (selfplay.is_none() || expert || menus) {
        return Err("--mechanics supports arena, learn and selfplay".into());
    }
    if interactive && (audit || learn || expert || menus) {
        return Err(
            "interactive decks support arena and selfplay without privileged previews".into(),
        );
    }
    let build = if interactive {
        interaction::deck
    } else if extended {
        advanced::extended
    } else if advanced {
        advanced::deck
    } else if mixed {
        mechanics::deck
    } else if spells {
        spell_deck
    } else {
        deck
    };
    let decks = [build(true), build(false)];
    let schema = if spells { SPELL_SCHEMA } else { SCHEMA };
    let mut out = io::BufWriter::new(io::stdout().lock());
    if let Some(path) = selfplay {
        let model = load(path)?;
        if practice
            && !model
                .combat
                .as_ref()
                .is_some_and(|h| h.open_decks && h.timing.is_none())
        {
            return Err("practice requires v10".into());
        }
        if audit
            && model
                .combat
                .as_ref()
                .and_then(|h| h.student.as_ref())
                .is_none()
        {
            return Err("audit requires a distilled attack model".into());
        }
        if learn
            && (model.combat.is_some()
                || model.plans.is_none()
                || model.mechanics.is_none()
                || model.value.is_some())
        {
            return Err("learn requires the v7 standalone coordinated mechanics policy".into());
        }
        if menus && (model.plans.is_none() || model.value.is_some()) {
            return Err("menus requires a standalone coordinated policy".into());
        }
        if expert && model.value.is_none() {
            return Err("expert needs a policy and value bundle".into());
        }
        for seed in first..end {
            let mut agent = Agent::new([Seat::Network(&model); 2], seed, expert && !plan_expert);
            agent.collect_combat = learn;
            agent.observe = observe;
            agent.audit = audit;
            agent.practice = practice;
            agent.plan_expert = plan_expert;
            agent.spells = spells;
            agent.expert = expert && !plan_expert;
            agent.self_play = !expert && !menus && !audit;
            agent.export_menus = menus;
            let winner =
                play(deal(seed, &decks), &mut agent).map_err(|e| format!("seed {seed}: {e}"))?;
            let mut record = if practice {
                json!({"schema":reserve::DATA,"seed":seed,"winner":winner,"boards":agent.combat_boards,"lessons":agent.lessons,"events":agent.events})
            } else if audit {
                json!({"schema":"ironsmith-attack-audit-v1","extended":extended,"advanced":advanced,"seed":seed,"winner":winner,"menus":agent.samples})
            } else if learn {
                json!({"schema":if observe {"ironsmith-observations-v1"} else {advanced::DATA},"extended":extended,"advanced":advanced,"seed":seed,"winner":winner,"boards":agent.combat_boards,"menus":agent.samples,"events":agent.events})
            } else if menus {
                json!({"schema":menus::SCHEMA,"seed":seed,"winner":winner,"samples":agent.samples})
            } else if expert {
                let schema = if plan_expert { joint::SCHEMA } else { schema };
                json!({"schema":schema,"seed":seed,"winner":winner,"samples":agent.samples,
                       "searched":agent.searched,"changed":agent.changed})
            } else {
                json!({"schema":duel::VALUE_SCHEMA,"seed":seed,"winner":winner,"boards":agent.boards})
            };
            record["starting_decks"] = json!(agent.lists.starting());
            if interactive {
                record["interaction"] = json!({"events":agent.events,"attacks":agent.samples});
            }
            writeln!(out, "{record}").map_err(|e| e.to_string())?;
        }
    } else if let Some((path, opponent)) = arena {
        let model = load(path)?;
        let other;
        let rival = match opponent {
            "teacher" => Seat::Teacher,
            "forge-simulation" => Seat::Forge(forge::Profile::Default),
            name if forge::Profile::parse(name).is_some() => {
                Seat::Forge(forge::Profile::parse(name).unwrap())
            }
            "random" => Seat::Random,
            _ => {
                other = load(opponent)?;
                Seat::Network(&other)
            }
        };
        let mut events: [mechanics::Counts; 2] = Default::default();
        let mut outcomes = vec![];
        let mut by_seat = [0u64; 2];
        let mut wins = 0;
        let mut draws = 0;
        let mut counts = [0; 4];
        let mut targets = [0u64; 4];
        let mut stats = duel::SearchStats::default();
        let mut ranked = 0;
        let mut reranked = 0;
        let mut searched = 0;
        let mut changed = 0;
        let mut pair_scores = [0u64; 5];
        for seed in first..end {
            // Identical deals, with the candidate playing both sides.
            let mut half_points = 0;
            for seat in 0..2 {
                let mut seats = [rival; 2];
                seats[seat] = Seat::Network(&model);
                let mut agent = Agent::new(seats, seed, false);
                if matches!(rival, Seat::Forge(_)) {
                    let rival_seat = 1 - seat;
                    let deck = &decks[(seed & 1) as usize ^ rival_seat];
                    agent.forge[rival_seat].register_deck(deck);
                    if opponent == "forge-simulation" {
                        agent.forge[rival_seat].set_simulation(deck);
                    }
                }
                match play(deal(seed, &decks), &mut agent)
                    .map_err(|e| format!("seed {seed}, seat {seat}: {e}"))?
                {
                    None => {
                        draws += 1;
                        half_points += 1;
                    }
                    Some(w) if w == seat => {
                        wins += 1;
                        by_seat[seat] += 1;
                        half_points += 2;
                    }
                    _ => {}
                }
                for role in 0..2 {
                    for (&key, &n) in &agent.events[seat ^ role] {
                        *events[role].entry(key).or_default() += n;
                    }
                }
                for (total, n) in targets.iter_mut().zip(agent.targets[seat]) {
                    *total += n;
                }
                stats.merge(agent.search_stats[seat]);
                ranked += agent.ranked[seat];
                reranked += agent.reranked[seat];
                searched += agent.searched[seat];
                changed += agent.changed[seat];
                for (total, choices) in counts.iter_mut().zip(agent.decisions[seat]) {
                    *total += choices;
                }
            }
            pair_scores[half_points] += 1;
            outcomes.push(half_points);
        }
        let mut result = json!({
            "pair_scores_in_half_points":pair_scores,
            "searched_combat_decisions":searched, "changed_plans":changed,
            "pairs": n, "first_seed": first, "opponent": opponent,
            "wins": wins, "losses": 2*n-wins-draws, "draws": draws,
            "candidate_decisions": {
                "priority": counts[0], "attack": counts[1], "block": counts[2],
            },
        });
        if mixed || model.mechanics.is_some() || !events[1].is_empty() {
            result["mechanics"] = json!({"mixed_decks":mixed,"advanced_decks":advanced,"extended_decks":extended,"interactive_decks":interactive,"wins_by_seat":by_seat,"candidate":events[0],"opponent":events[1],"pair_half_points":outcomes});
        }
        if interactive {
            result["starting_decks"] =
                json!(interaction::Lists::new([&decks[0], &decks[1]]).starting());
        }
        if model.opponent.is_some() || model.reply_weight > 0. {
            result["extended_search"] = json!({"block_predictions":stats.predicted,
                "block_revisions":stats.revised,"reply_nodes":stats.nodes,"counterattacks":stats.replies});
        }
        if model.plans.is_some() {
            result["ranked_declarations"] = json!(ranked);
            result["changed_by_ranker"] = json!(reranked);
        }
        if spells {
            result["candidate_decisions"]["target"] = json!(counts[3]);
            result["targets"] = json!({"opponent": targets[0], "enemy_creature": targets[1],
                "friendly": targets[2], "missed_lethal": targets[3]});
        }
        writeln!(out, "{result}").map_err(|e| e.to_string())?;
    } else {
        for seed in first..end {
            let mut agent = Agent::new([Seat::Teacher; 2], seed, true);
            agent.spells = spells;
            let winner =
                play(deal(seed, &decks), &mut agent).map_err(|e| format!("seed {seed}: {e}"))?;
            let record = json!({
                "schema": schema, "seed": seed, "winner": winner, "samples": agent.samples,
                "starting_decks":agent.lists.starting(),
            });
            writeln!(out, "{record}").map_err(|e| e.to_string())?;
        }
    }
    out.flush().map_err(|e| e.to_string())
}

fn main() {
    let result = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
