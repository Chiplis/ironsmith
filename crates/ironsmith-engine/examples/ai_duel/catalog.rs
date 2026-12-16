//! One fixed pair per worker. Cache compiled faces across repeated deals.
use crate::{Agent, CardDefinition, Model, Seat, deal_format};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Write},
};

pub(crate) fn decks(data: &Value, pair: [usize; 2]) -> Result<[Vec<CardDefinition>; 2], String> {
    let mut cache = BTreeMap::new();
    let mut decks = [vec![], vec![]];
    for (deck, i) in decks.iter_mut().zip(pair) {
        let entry = &data["decks"][i];
        let command = matches!(
            entry["format"].as_str(),
            Some("commander" | "paupercommander")
        );
        let main = entry["main"].as_object().ok_or("missing mainboard")?;
        let mut add = |name: &str, count: usize| -> Result<(), String> {
            if !cache.contains_key(name) {
                let text = data["cards"][name]
                    .as_str()
                    .ok_or_else(|| format!("missing {name}"))?;
                let definition =
                    ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false)
                        .map_err(|e| format!("{name}: {e}"))?;
                if ironsmith::cards::generated_definition_has_unimplemented_content(&definition) {
                    return Err(format!("incomplete {name}"));
                }
                cache.insert(name.to_owned(), definition);
            }
            deck.extend(std::iter::repeat_n(cache[name].clone(), count));
            Ok(())
        };
        let mut size = 0;
        for (name, quantity) in main {
            let n = quantity
                .as_u64()
                .filter(|n| (1..=99).contains(n))
                .ok_or("invalid count")? as usize;
            size += n;
            add(name, n)?;
        }
        if command {
            if size != 99 {
                return Err("expected 99 cards before commander".into());
            }
            let leaders = entry["leaders"]
                .as_array()
                .filter(|v| v.len() == 1)
                .ok_or("need one commander")?;
            add(leaders[0].as_str().ok_or("missing commander")?, 1)?;
        } else if size != 60 {
            return Err("expected a complete mainboard".into());
        }
    }
    Ok(decks)
}

fn failed_activation(error: &str) -> bool {
    matches!(
        error,
        "Invalid state: unused planned mana decision witness"
            | "Invalid state: planned mana ability is no longer legal: Object not found"
    )
}

// Dungeons are outside the main decks. Use the same source blocks as
// the registry and lean browser host, once per native catalog worker.
pub(crate) fn register_dungeons() -> Result<(), String> {
    let source: Value = serde_json::from_str(include_str!(
        "../../../ironsmith-card-source/data/dungeons.json"
    ))
    .map_err(|e| e.to_string())?;
    let cards = source["dungeons"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("missing dungeon catalog")?;
    for card in cards {
        let field = |key: &str| card[key].as_str().ok_or("incomplete dungeon source");
        let name = field("name")?;
        let text = format!("Type: {}\n{}", field("type_line")?, field("oracle_text")?);
        let definition =
            ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false)
                .map_err(|e| format!("{name}: {e}"))?;
        ironsmith::dungeon::register_dungeon_definition(&definition)?;
    }
    Ok(())
}

pub fn run(args: &[String], mode: &str) -> Result<(), String> {
    let defense = mode == "defense-data";
    let outcomes = mode == "unified-data";
    let burn = mode == "burn-probe";
    let strategy = mode == "strategy";
    let [file, left, right, old, new] = args else {
        return Err(
            "(catalog|strategy|coach|search-arena|search-deep) DECKS.json LEFT_IDX RIGHT_IDX BASELINE.json CANDIDATE.json"
                .into(),
        );
    };
    let data: Value = serde_json::from_slice(&std::fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let index = |s: &str| s.parse::<usize>().map_err(|e| e.to_string());
    let pair = [index(left)?, index(right)?];
    let fmt = data["decks"][pair[0]]["format"]
        .as_str()
        .ok_or("missing format")?;
    if data["decks"][pair[1]]["format"] != fmt {
        return Err("mixed format".into());
    }
    register_dungeons()?;
    let decks = decks(&data, pair)?;
    let fitting = mode == "opening-fit";
    let opening_features = mode == "opening-features";
    if (fitting || opening_features)
        && (data["decks"][pair[0]]["split"] != data["decks"][pair[1]]["split"]
            || !matches!(
                data["decks"][pair[0]]["split"].as_str(),
                Some("train" | "test")
            ))
    {
        return Err("expected one opening split".into());
    }
    let paired = mode == "spell-worlds";
    let collect = matches!(mode, "positions" | "positions-alt" | "spell-worlds");
    let impact = matches!(mode, "impact" | "belief");
    if (defense
        || outcomes
        || fitting
        || burn
        || collect
        || matches!(mode, "tournament" | "contrast")
        || impact)
        && pair.iter().any(|&i| {
            data["decks"][i]["split"]
                != if defense || outcomes || fitting || burn || collect || impact {
                    "train"
                } else {
                    "test"
                }
        })
    {
        return Err("incorrect deck split".into());
    }
    // This command owns its worker thread. Exact execution still verifies payment.
    ironsmith::game_loop::set_priority_analysis_bounded(true);
    // Avoid an exhaustive proof of every offered spell. The selected route
    // still has to pass the authoritative payment planner.
    ironsmith::game_loop::set_priority_analysis_bounded_proof_budget(0);
    let old = Model::load(old)?;
    let new = Model::load(new)?;
    for model in [&old, &new] {
        if model.value.is_some() || model.combat.as_ref().is_some_and(|m| m.lookahead) {
            return Err("catalog games require public-state policies".into());
        }
    }
    let mut out = io::stdout().lock();
    let mut cache = crate::duel::Replay::default();
    for line in io::stdin().lock().lines() {
        if mode == "belief" {
            let [seed, probe, turn, count]: [u64; 4] =
                serde_json::from_str(&line.map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            let mut row = crate::belief::collect(
                &decks,
                fmt,
                &old,
                seed,
                probe as usize,
                u32::try_from(turn).map_err(|_| "turn overflow")?,
                count as usize,
            )
            .unwrap_or_else(|e| json!({"error":e,"worlds":[]}));
            row["pair"] = json!(pair);
            row["seed"] = json!(seed);
            row["probe"] = json!(probe);
            writeln!(out, "{row}")
                .and_then(|_| out.flush())
                .map_err(|e| e.to_string())?;
            continue;
        }
        // candidate seat 2 = two baseline seats, probe 0 = no intervention
        let request = line.map_err(|e| e.to_string())?;
        let (command, comparison) = if paired {
            let [seed, index, alternate, first, count]: [u64; 5] =
                serde_json::from_str(&request).map_err(|e| e.to_string())?;
            (
                [seed, 2, 0],
                Some(crate::spell_worlds::Comparison::new(
                    index, alternate, first, count,
                )?),
            )
        } else {
            (
                serde_json::from_str::<[u64; 3]>(&request).map_err(|e| e.to_string())?,
                None,
            )
        };
        let [seed, seat, probe] = command;
        let probe = if defense {
            if seat >= 2
                || probe > 3
                || new.defense.is_some()
                || new.horizon.is_some()
                || new.academy.is_some()
                || new.unified.is_some()
            {
                return Err("invalid defense probe".into());
            }
            0
        } else {
            probe
        };
        if ((burn || impact) && seat != 2) || seat > 2 || (probe != 0 && seat != 2) {
            return Err("invalid candidate or probe".into());
        }
        if mode == "contrast" || opening_features {
            if seat >= 2 || probe != 0 {
                return Err("expected a player seat and no intervention".into());
            }
            // Only compare first-seven choices. The protocol does not play
            // a game or reveal either library, hand or an outcome label.
            let (game, lists) = deal_format(seed, &decks, fmt);
            let p = crate::PlayerId::from_index(seat as u8);
            let choice = |model: &Model| {
                let plan = crate::opening::Plan::new(
                    Seat::Network(model),
                    &lists.starting()[seat as usize],
                );
                model.opening && crate::opening::wants_redraw(&game, p, plan, true)
            };
            let mut row = json!({"seed":seed,"seat":seat,"redraw":[choice(&old),choice(&new)]});
            if opening_features {
                row["features"] = json!(
                    crate::opening::visible_seven(&game, p)
                        .ok_or("expected seven observed cards")?
                );
            }
            writeln!(out, "{row}")
                .and_then(|_| out.flush())
                .map_err(|e| e.to_string())?;
            continue;
        }
        if mode == "coach" {
            if seat != 2 || probe != 0 || pair.iter().any(|&i| data["decks"][i]["split"] != "train")
            {
                return Err("coach accepts training self-play only".into());
            }
            let mut row = crate::coach::collect(seed, &decks, fmt, &old);
            row["pair"] = json!(pair);
            row["seed"] = json!(seed);
            row["seat"] = json!(seat);
            row["probe"] = json!(probe);
            row["error"] = Value::Null;
            writeln!(out, "{row}")
                .and_then(|_| out.flush())
                .map_err(|e| e.to_string())?;
            continue;
        }
        if matches!(mode, "search-arena" | "search-deep")
            && (seat > 1 || pair.iter().any(|&i| data["decks"][i]["split"] != "test"))
        {
            return Err("search arena requires a candidate seat and held-out decks".into());
        }
        let mut seats = [Seat::Network(&old); 2];
        if seat < 2 {
            seats[seat as usize] = Seat::Network(&new)
        }
        // A confirmed mana plan can fail during native activation replay.
        // Discard the invalid state entirely. Replay the exact same shuffle
        // and decline only that exact failed plan through the public prompt.
        // Never use the outcome to decide whether a game should be replayed.
        let mut declined = Vec::new();
        let (agent, result, search) = loop {
            let mut search = (matches!(mode, "search-arena" | "search-deep"))
                .then(|| crate::coach::Search::new(&decks, &new, Some(seat as usize)));
            if let Some(ref mut audit) = search {
                audit.deep = mode == "search-deep";
            }
            let mut agent = Agent::new(seats, seed, false);
            if [&old, &new].iter().any(|m| m.planner.is_some()) {
                agent.planner.load([&decks[0], &decks[1]]);
            }
            agent.planner.comparison = comparison.clone().map(Box::new);
            agent.planner.collect = collect && !paired;
            agent.planner.alternate = mode == "positions-alt";
            agent.spells = true;
            if defense {
                agent.defense = Some(crate::defense::State::teacher(
                    seat as usize,
                    command[2] as u8,
                ));
            }
            if outcomes {
                if seat != 2
                    || probe != 0
                    || old.horizon.is_some()
                    || old.academy.is_some()
                    || old.unified.is_some()
                {
                    return Err("use the base policy and seat 2 for outcome traces".into());
                }
                agent.study = Some(Box::new(crate::unified::Study::record()));
            }
            agent.prompts.trace = true;
            agent.prompts.burn = burn;
            agent.prompts.impact = impact;
            agent.prompts.strategy = strategy;
            agent.prompts.probe = probe as usize;
            agent.payments.declined_plans = declined.clone();
            cache.prepare(seed, probe);
            let (mut game, lists) = deal_format(seed, &decks, fmt);
            for (s, policy) in seats.iter().enumerate() {
                if matches!(policy,Seat::Network(m) if m.opening) {
                    let n = crate::opening::redraw(
                        &mut game,
                        crate::PlayerId::from_index(s as u8),
                        seed,
                        crate::opening::Plan::new(*policy, &lists.starting()[s]),
                    )?;
                    agent.events[s].insert("mulligans", n as _);
                }
            }
            let result = crate::duel::play_with_replay(
                (game, lists),
                &mut agent,
                (seat == 2 && !paired && declined.is_empty()).then_some(&mut cache),
                search.as_mut(),
            );
            if matches!(&result,Err(e) if failed_activation(e))
                && let Some(key) = agent.payments.last_confirmation
                && declined.len() < 3
                && !declined.contains(&key)
            {
                declined.push(key);
                continue;
            }
            break (agent, result, search);
        };
        let (winner, error) = match result {
            Ok(w) => (w, None),
            Err(e) => (None, Some(e)),
        };
        let t = agent.prompts;
        let mut report = json!({"pair":pair,"seed":seed,"seat":seat,"probe":probe,"winner":winner,
            "error":error,"turn":t.turn,"categories":t.counts,"menus":t.menus,
            "discarded_plans":declined.len(),"cycle_breaks":agent.payments.cycle_breaks,"payments":[agent.payments.rejected,agent.payments.retried,agent.payments.recovered,agent.payments.command_casts],"cancelled":t.cancelled,"material":t.material});
        if defense {
            report["branch"] = json!(command[2]);
            report["decisions"] = json!(agent.defense.as_ref().unwrap().log);
            report["menus"] = Value::Null;
        }
        if outcomes {
            report["decisions"] = json!(agent.study.as_ref().unwrap().recorded);
        }
        if fitting || collect || mode == "tournament" {
            report["positions"] = json!(agent.planner.positions);
            report["choices"] = json!(agent.planner.choices);
            report["menus"] = Value::Null;
        }
        if let Some(comparison) = agent.planner.comparison {
            comparison.write(&decks, &agent.lists, &old, &mut report);
        }
        report["events"] = json!(agent.events);
        report["ranked_attacks"] = json!(agent.ranked);
        report["joint_changes"] = json!([0, 1].map(|i| {
            agent.events[i]
                .get("joint_value_changes")
                .copied()
                .unwrap_or_default()
        }));
        if let Some(search) = search {
            report["search"] = json!({"lessons":search.lessons,"skips":search.skips});
        }
        if strategy {
            report["boards"] = json!(t.snapshots);
            report["strategy"] = json!(1);
        }
        writeln!(out, "{report}")
            .and_then(|_| out.flush())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod arena_tests {
    #[test]
    fn reject_only_recognized_plan_replay_errors() {
        assert!(super::failed_activation(
            "Invalid state: planned mana ability is no longer legal: Object not found"
        ));
        assert!(super::failed_activation(
            "Invalid state: unused planned mana decision witness"
        ));
        assert!(!super::failed_activation("Invalid state: Object not found"));
        assert!(!super::failed_activation(
            "turn cap reached, no result recorded"
        ));
    }
}

pub fn encode() -> Result<(), String> {
    use crate::cards::{SCHEMA, face, features};
    let mut out = io::BufWriter::new(io::stdout().lock());
    for (i, line) in io::stdin().lock().lines().enumerate() {
        let input: serde_json::Value = serde_json::from_str(&line.map_err(|e| e.to_string())?)
            .map_err(|e| format!("line {}: {e}", i + 1))?;
        let field = |k: &str| {
            input[k]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| format!("line {}: missing {k}", i + 1))
        };
        let name = field("name")?;
        let d =
            ironsmith_compiler_runtime::compile_to_runtime_definition(name, field("text")?, false)
                .map_err(|e| format!("line {}: {e}", i + 1))?;
        if ironsmith::cards::generated_definition_has_unimplemented_content(&d) {
            return Err(format!("line {}: incomplete definition", i + 1));
        }
        writeln!(
            out,
            "{}",
            json!({"schema":SCHEMA,"name":name,"features":features(&face(&d))})
        )
        .map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())
}

/// Evaluate the London opening rule without looking at the rest of the game.
pub fn opening_sample(args: &[String]) -> Result<(), String> {
    let [path, count, seed, indices @ ..] = args else {
        return Err("expected manifest, sample size, seed and deck indices".into());
    };
    let count = count
        .parse::<usize>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or("invalid sample size")?;
    let seed = seed.parse::<u64>().map_err(|_| "invalid seed")?;
    if indices.is_empty() {
        return Err("missing deck indices".into());
    }
    let data: Value = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    for index in indices {
        let i = index.parse::<usize>().map_err(|_| "invalid deck index")?;
        let [deck, _] = decks(&data, [i, i])?;
        if deck.len() != 60 {
            return Err("expected 60 cards".into());
        }
        let mut g = crate::GameState::new(vec!["pilot".into(), "foe".into()], 20);
        let p = crate::PlayerId::from_index(0);
        for card in &deck {
            g.create_object_from_definition(card, p, crate::Zone::Hand);
        }
        let sample = crate::opening::sample(&g, p, seed ^ (i as u64), count)?;
        println!(
            "{}",
            json!({
              "index":i,"id":data["decks"][i]["id"],"format":data["decks"][i]["format"],
              "name":data["decks"][i]["name"],"samples":count,"seed":seed ^ (i as u64),
              "kept":sample.kept,"strict":sample.strict,"reanimator":sample.reanimator,
              "wildfire":sample.wildfire,"wildfire_by_lands":sample.wildfire_by_lands,
              "prowess":sample.prowess,"declined_by_lands":sample.declined_by_lands,
              "kept_by_lands":sample.kept_by_lands,"prowess_by_lands":sample.prowess_by_lands
            })
        );
    }
    Ok(())
}

// Replay externally supplied seven-card decisions. The probe supplies no
// opponent hand, future draws, labels or results. Only use known lists.
pub fn probe_openers(args: &[String]) -> Result<(), String> {
    let [file, policy] = args else {
        return Err("probe-openers cases.json model.json".into());
    };
    let data: Value = serde_json::from_slice(&std::fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let policy = Model::load(policy)?;
    let list: crate::interaction::List =
        serde_json::from_value(data["list"].clone()).map_err(|e| e.to_string())?;
    if list.values().sum::<usize>() != 60 {
        return Err("expected a duel deck".into());
    }
    let plan = crate::opening::Plan::new(Seat::Network(&policy), &list);
    let mut cards = BTreeMap::new();
    for (name, text) in data["cards"].as_object().ok_or("card dictionary")? {
        let d = ironsmith_compiler_runtime::compile_to_runtime_definition(
            name,
            text.as_str().ok_or("missing text")?,
            false,
        )
        .map_err(|e| e.to_string())?;
        if ironsmith::cards::generated_definition_has_unimplemented_content(&d) {
            return Err(format!("incomplete {name}"));
        }
        cards.insert(name, d);
    }
    for hand in data["hands"].as_array().ok_or("hand list")? {
        let hand = hand
            .as_array()
            .filter(|h| h.len() == 7)
            .ok_or("expected seven cards")?;
        let mut result = vec![];
        for i in 0..2 {
            let mut g = crate::GameState::new(vec!["A".into(), "B".into()], 20);
            let mut rest = list.clone();
            let p = crate::PlayerId::from_index(i);
            for item in hand {
                let name = item.as_str().ok_or("card name")?;
                let n = rest
                    .get_mut(name)
                    .filter(|n| **n > 0)
                    .ok_or("card not in list")?;
                *n -= 1;
                let d = cards.get(&name.to_owned()).ok_or("unknown card")?;
                g.create_object_from_definition(d, p, crate::Zone::Hand);
            }
            result.push(!policy.opening || !crate::opening::wants_redraw(&g, p, plan, true));
        }
        println!("{}", json!(result));
    }
    Ok(())
}

#[cfg(test)]
mod venture_tests {
    use super::*;
    use crate::{
        duel,
        finishers::tests::{compile, puzzle, test_model},
        interaction::Lists,
    };

    #[test]
    fn native_dungeons_match_ordinary_and_restricted_entry() {
        register_dungeons().unwrap();
        let ordinary = ironsmith::dungeon::venture_dungeon_names(None);
        assert_eq!(
            ordinary,
            [
                "Dungeon of the Mad Mage",
                "Lost Mine of Phandelver",
                "Tomb of Annihilation"
            ]
        );
        assert_eq!(
            ironsmith::dungeon::venture_dungeon_names(Some("Undercity")),
            ["Undercity"]
        );
    }

    #[test]
    fn chain_resolves_through_the_engine_past_sixteen_casts() {
        register_dungeons().unwrap();
        let lich = compile(
            "Acererak the Archlich",
            "Mana cost: {2}{B}\nType: Legendary Creature — Zombie Wizard\nPower/Toughness: 5/5\nWhen Acererak enters, if you haven't completed Tomb of Annihilation, return Acererak to its owner's hand and venture into the dungeon.",
        );
        let engine = compile(
            "Aluren",
            "Mana cost: {2}{G}{G}\nType: Enchantment\nAny player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash.",
        );
        let (mut g, d) = puzzle(&[lich], &[engine], &[]);
        g.players[1].life = 6;
        let m = test_model("venture", "drain-v1");
        let mut a = Agent::new([Seat::Network(&m); 2], 17, false);
        a.spells = true;
        a.planner.load([&d[0], &d[1]]);
        a.prompts.trace = true;
        let result = duel::play((g, Lists::new([&d[0], &d[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))) && a.prompts.turn == 1,
            "{result:?} {:?}",
            a.events
        );
        assert_eq!(a.events[0]["venture_cast"], 23);
        assert_eq!(a.events[0]["venture_room"], 18);
        assert_eq!(a.payments.cycle_breaks, 0);
    }
}

// Use the production feature encoder to replay anonymous early land choices.
// Hand order, timestamps, draft IDs and eventual outcomes never enter scoring.
pub fn land_rows(file: &str) -> Result<(), String> {
    use crate::resources::development::{Card, rows};
    let data: Value = serde_json::from_slice(&std::fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mut defs = vec![];
    for item in data["cards"].as_array().ok_or("missing card catalog")? {
        let name = item[0].as_str().ok_or("missing name")?;
        let text = item[1].as_str().ok_or("missing definition")?;
        let d = ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false)
            .map_err(|e| format!("{name}: {e}"))?;
        if ironsmith::cards::generated_definition_has_unimplemented_content(&d) {
            return Err(format!("unsupported {name}"));
        }
        defs.push(Card::read(&crate::cards::face(&d)));
    }
    let cards = |items: &Value| {
        items
            .as_array()
            .ok_or("expected card array")?
            .iter()
            .map(|v| {
                defs.get(v.as_u64().ok_or("expected index")? as usize)
                    .ok_or("unknown card")
            })
            .collect::<Result<Vec<_>, _>>()
    };
    let mut lists = vec![];
    for list in data["decks"].as_array().ok_or("missing decklists")? {
        let mut demand = [0.; 5];
        for card in cards(list)? {
            for (x, v) in demand.iter_mut().zip(card.demand) {
                *x += v
            }
        }
        lists.push(demand);
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    for (idx, example) in data["rows"]
        .as_array()
        .ok_or("missing observations")?
        .iter()
        .enumerate()
    {
        let deck = *lists
            .get(example[0].as_u64().ok_or("missing deck")? as usize)
            .ok_or("unknown deck")?;
        let hand = cards(&example[1])?;
        let board = cards(&example[2])?;
        let options = cards(&example[3])?;
        if options.iter().any(|c| !c.land || c.mana == 0) || board.len() > 3 {
            continue;
        }
        let scores = rows(&board, &hand, deck, &options);
        let dual = options.iter().any(|c| c.mana.count_ones() > 1);
        writeln!(out, "{}", json!([idx, scores, dual])).map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())
}
