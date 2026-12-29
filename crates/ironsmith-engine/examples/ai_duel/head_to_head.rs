//! Two independent search controllers drive the same engine as the browser.
//! One process owns one model and one pair of decks. No replay across seats.
use crate::{
    Agent, Model, Seat, catalog, deal_format, forge,
    guide::{Guide, PolicyKind},
};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead},
    rc::Rc,
    time::Instant,
};

// The generic catalog compiler accepts single faces. Compile and link
// the second face before dealing, then register each pair front first.
fn link_faces(
    data: &Value,
    decks: &mut [Vec<crate::CardDefinition>; 2],
) -> Result<Vec<[crate::CardDefinition; 2]>, String> {
    let mut pairs = Vec::new();
    let Some(links) = data["links"].as_object() else {
        return Ok(pairs);
    };
    for (name, link) in links {
        let mut copies = decks.iter_mut().flatten().filter(|def| def.name() == name);
        let Some(first) = copies.next() else { continue };
        let other = link["back"].as_str().ok_or("missing back")?;
        let text = data["cards"][other].as_str().ok_or("missing face text")?;
        let mut back =
            ironsmith_compiler_runtime::compile_to_runtime_definition(other, text, false)
                .map_err(|e| format!("{other}: {e}"))?;
        if ironsmith::cards::generated_definition_has_unimplemented_content(&back) {
            return Err(format!("incomplete {other}"));
        }
        if link["blue"] == true {
            back.card.color_indicator = Some(ironsmith::color::ColorSet::BLUE);
        }
        for face in [&mut *first, &mut back] {
            face.card.transforming_dfc = link["transform"] == true;
            face.card.linked_face_layout = ironsmith::card::LinkedFaceLayout::TransformLike;
        }
        first.card.other_face = Some(back.card.id);
        first.card.other_face_name = Some(other.to_owned());
        back.card.other_face = Some(first.card.id);
        back.card.other_face_name = Some(name.to_owned());
        for def in copies {
            *def = first.clone();
        }
        pairs.push([first.clone(), back]);
    }
    Ok(pairs)
}

/// `card-texts DECKS.json`: the exact text the reader hashes for each card
/// (train_reader.py reads it), by name.
pub fn card_texts(args: &[String]) -> Result<(), String> {
    let [file] = args else {
        return Err("card-texts DECKS.json".into());
    };
    let data: Value = serde_json::from_slice(&std::fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    catalog::register_dungeons()?;
    let n = data["decks"].as_array().map_or(0, Vec::len);
    let mut out = serde_json::Map::new();
    for i in 0..n {
        let Ok(mut decks) = catalog::decks(&data, [i, i]) else {
            continue;
        };
        let linked = link_faces(&data, &mut decks).unwrap_or_default();
        for def in decks.iter().flatten().chain(linked.iter().flatten()) {
            out.entry(def.name().to_owned())
                .or_insert_with(|| Value::String(crate::guide::reader::card_text(def)));
        }
    }
    println!("{}", Value::Object(out));
    Ok(())
}

// Experimental first-seven weights belong only to the native trial controller.
// Initial hand features are computed before taking either intervention.
struct LondonHead {
    coefficients: [f64; 36],
    margin: f64,
}

impl LondonHead {
    fn load(path: &str) -> Result<Option<Self>, String> {
        let data: Value = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let Some(head) = data.get("london_trial") else {
            return Ok(None);
        };
        let values: Vec<f64> =
            serde_json::from_value(head["coefficients"].clone()).map_err(|e| e.to_string())?;
        let margin = head["margin"].as_f64().ok_or("missing London margin")?;
        if head["schema"] != "paired-seven-v1"
            || !(0.0..=1.).contains(&margin)
            || values.iter().any(|w| !w.is_finite() || w.abs() > 5.)
        {
            return Err("invalid London trial weights".into());
        }
        Ok(Some(Self {
            coefficients: values.try_into().map_err(|_| "expected 36 coefficients")?,
            margin,
        }))
    }

    fn choose(&self, hand: [i32; 32], prior: bool, special: Option<bool>) -> bool {
        let features = hand.into_iter().chain([
            1,
            i32::from(prior),
            i32::from(special == Some(true)),
            i32::from(special == Some(false)),
        ]);
        let gain: f64 = self
            .coefficients
            .iter()
            .zip(features)
            .map(|(w, v)| w * f64::from(v))
            .sum();
        if gain.abs() <= self.margin {
            prior
        } else {
            gain > 0.
        }
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    let [file, left, right, checkpoint, extra @ ..] = args else {
        return Err("head-to-head DECKS.json LEFT RIGHT V115.json [CANDIDATE.json]".into());
    };
    let data: Value = serde_json::from_slice(&std::fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let idx = |s: &str| s.parse::<usize>().map_err(|e| e.to_string());
    let pair = [idx(left)?, idx(right)?];
    let format = data["decks"][pair[0]]["format"]
        .as_str()
        .ok_or("missing format")?;
    if data["decks"][pair[1]]["format"] != format {
        return Err("mixed format".into());
    }
    catalog::register_dungeons()?;
    let mut decks = catalog::decks(&data, pair)?;
    let linked = link_faces(&data, &mut decks)?;
    let pilot = |path: &str| -> Result<&'static Model, String> {
        let model = Model::load(path)?;
        if model.value.is_some() || model.combat.as_ref().is_some_and(|m| m.lookahead) {
            return Err("requires a public-state direct pilot".into());
        }
        Ok(Box::leak(Box::new(model)))
    };
    let model = pilot(checkpoint)?;
    // Same frozen UI networks in both seats, independent of any tuning flags.
    let shared = crate::guide::Knobs::parse(
        &std::env::var("IRONSMITH_MATCH_WEIGHTS").unwrap_or_default(),
    )?;
    let candidate = match extra {
        [] => None,
        [path] => Some(pilot(path)?),
        _ => return Err("expected at most one candidate pilot".into()),
    };
    let london_head = extra
        .first()
        .map(|p| LondonHead::load(p))
        .transpose()?
        .flatten();
    let card_sampler = std::env::var_os("IRONSMITH_CARD_RECORD")
        .map(|_| crate::guide::ace::Student::load(None))
        .transpose()?
        .map(Rc::new);
    let london = std::env::var_os("IRONSMITH_LONDON").is_some();
    ironsmith::game_loop::set_priority_analysis_bounded(true);
    ironsmith::game_loop::set_priority_analysis_bounded_proof_budget(0);
    let live = std::env::var("IRONSMITH_TRANSFORMER_VALUE").ok()
        .map(|v| crate::guide::belief::Trainer::load(&v, None)).transpose()?;
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let (seed, bots): (u64, [&str; 2]) =
            serde_json::from_str(&line).map_err(|e| e.to_string())?;
        let start = Instant::now();
        let lists = [
            &decks[seed as usize & 1][..],
            &decks[1 ^ (seed as usize & 1)][..],
        ];
        let mut seats = [Seat::Network(model); 2];
        let mut guides = [None, None];
        let mut openings = [false; 2];
        let mut manual = [0; 2];
        let mut forced = [None; 2];
        let mut use_head = [false; 2];
        for (i, &spec) in bots.iter().enumerate() {
            // "ironsmith:budget=288,worlds=5" tunes one controller's search.
            let (bot, knobs) = match spec.split_once(':') {
                Some((bot, k)) => (bot, shared.with_options(k)?),
                None => (spec, shared),
            };
            // Select the direct pilot by controller, never by seat. Guide::prepare
            // copies that seat's pilot for both sides of its private simulations.
            let bot = if bot == "ironsmith-trial" {
                seats[i] = Seat::Network(candidate.ok_or("trial needs candidate pilot")?);
                use_head[i] = london_head.is_some();
                "ironsmith"
            } else {
                bot
            };
            manual[i] = knobs.manual;
            openings[i] = bot == "ironsmith" && knobs.opening;
            let new = |kind| Guide::with_knobs(lists, kind, knobs);
            match bot {
                "transformer" => {
                    if !cfg!(unix) || live.is_none() || std::env::var_os("IRONSMITH_TRANSFORMER_SOCKET").is_none() {
                        return Err("missing transformer server".into());
                    }
                    manual[i] = 0;
                }
                "v115" => (),
                "v115-ui" => openings[i] = true,
                "v115-keep" | "v115-redraw" => {
                    if !london
                        || pair.iter().any(|&j| {
                            !matches!(
                                data["decks"][j]["split"].as_str(),
                                Some("train" | "validation")
                            )
                        })
                    {
                        return Err(
                            "opening trials require London training or validation games".into()
                        );
                    }
                    openings[i] = true;
                    forced[i] = Some(bot == "v115-redraw");
                }
                "ironsmith" => guides[i] = Some(new(PolicyKind::IronSmith)?),
                "ace" => guides[i] = Some(new(PolicyKind::Ace)?),
                "guide-long" => guides[i] = Some(new(PolicyKind::GuideLong)?),
                "basilisk" => guides[i] = Some(new(PolicyKind::Basilisk)?),
                _ => seats[i] = Seat::Forge(forge::Profile::parse(bot).ok_or("unknown bot")?),
            }
        }
        let guides = Rc::new(guides);
        let mut agent = Agent::new(seats, 0, false);
        agent.spells = true;
        for i in 0..2 {
            agent.forge_delegate[i] = crate::guide::delegation(manual[i]);
        }
        agent.planner.budget = Some(0);
        for (memory, deck) in agent.forge.iter_mut().zip(lists) {
            memory.register_deck(deck)
        }
        let trace = Rc::new(std::cell::RefCell::new(crate::guide::belief::Examples::default()));
        trace.borrow_mut().seed = seed;
        let neural = bots.map(|b| b == "transformer");
        if let Some(trainer) = live {
            trainer.attach(&mut agent,trace.clone());
        }
        let actor = agent.guide.take();
        let hooks = guides.clone();
        // IRONSMITH_RECORD=1: value features for each seat once per turn,
        // labelled with the result after the game (train_guide_value.py).
        let record = std::env::var_os("IRONSMITH_RECORD").is_some();
        let samples: Rc<std::cell::RefCell<Vec<(u32, usize, Vec<f32>)>>> = Default::default();
        let seen = Rc::new(std::cell::Cell::new(u32::MAX));
        let log = samples.clone();
        let record_hands = std::env::var_os("IRONSMITH_HAND_RECORD").is_some();
        let hands = Rc::new(std::cell::RefCell::new(Vec::new()));
        let hand_log = hands.clone();
        let sampler = card_sampler.clone();
        let cards = Rc::new(std::cell::RefCell::new(Vec::new()));
        let card_log = cards.clone();
        agent.guide = Some(Rc::new(move |a, g, r, q, state, c| {
            if record && seen.get() != g.turn.turn_number {
                seen.set(g.turn.turn_number);
                let value = crate::guide_value::Value::get().expect("value heads");
                for p in [
                    ironsmith::PlayerId::from_index(0),
                    ironsmith::PlayerId::from_index(1),
                ] {
                    if let Some(x) = value.features(g, p) {
                        if record_hands {
                            if let Some(row) =
                                crate::guide::hand_prior::sample(g, &a.lists, p.index())
                            {
                                hand_log.borrow_mut().push(row);
                            }
                        }
                        if let Some(sampler) = &sampler {
                            card_log.borrow_mut().push(sampler.card_sample(g, p));
                        }
                        log.borrow_mut()
                            .push((g.turn.turn_number, p.index(), x.to_vec()));
                    }
                }
            }
            if neural[c.player().index()] {
                actor.as_ref().unwrap()(a,g,r,q,state,c)
            } else if let Some(controller) = &hooks[c.player().index()] {
                controller.prepare(a, g, r, q, state, c)
            } else {
                a.port = None;
            }
        }));
        let (mut game, lists) = deal_format(seed, &decks, format);
        for def in linked.iter().flatten() {
            game.register_linked_face_definition(def);
        }
        // Apply the same London policy and per-seat shuffle streams to both
        // network players. Leave historical no-redraw experiments reproducible.
        let mut intervention = None;
        let mut mulligans = [0; 2];
        if london {
            for (i, &seat) in seats.iter().enumerate() {
                let p = ironsmith::PlayerId::from_index(i as u8);
                if crate::opening::enabled(&agent, p) {
                    let plan = crate::opening::Plan::new(seat, &lists.starting()[i]);
                    let first = if openings[i] {
                        crate::opening::competitive_redraw(&game, p, &lists)
                    } else {
                        None
                    };
                    let first = if manual[i] & 8 != 0 {
                        crate::opening::mana_redraw(&game, p).or(first)
                    } else {
                        first
                    };
                    let first = if forced[i].is_some() || use_head[i] {
                        let hand =
                            crate::opening::visible_seven(&game, p).ok_or("expected seven")?;
                        let prior = first
                            .unwrap_or_else(|| crate::opening::wants_redraw(&game, p, plan, true));
                        if let Some(action) = forced[i] {
                            intervention = Some(json!({"seat":i,"hand":hand,
                                "prior":prior,"special":first,"redraw":action}));
                            Some(action)
                        } else {
                            Some(london_head.as_ref().unwrap().choose(hand, prior, first))
                        }
                    } else {
                        first
                    };
                    let n = if let Some(t) = live.filter(|t| t.full && neural[i]) {
                        crate::opening::redraw_policy(&mut game,p,seed,plan,first,|g,items,b|
                            t.decide(&mut trace.borrow_mut(),g,p,None,items,b))?
                    } else {
                        crate::opening::redraw_with_first(&mut game, p, seed, plan, first)?
                    };
                    mulligans[i] = n;
                    if n > 0 {
                        agent.events[i].insert("mulligans", n as _);
                    }
                }
            }
        }
        game.set_random_seed(seed);
        let result = crate::duel::play((game, lists), &mut agent);
        let (winner, error) = match result {
            Ok(w) => (w, None),
            Err(e) => (None, Some(e)),
        };
        let belief = guides.each_ref().map(|g| g.as_ref().map(Guide::belief_counts));
        let stats = guides.each_ref().map(|g| g.as_ref().map(Guide::counts));
        let finishes = guides.each_ref().map(|g| g.as_ref().map(Guide::finishes));
        let coverage = guides.each_ref().map(|g| g.as_ref().map(Guide::coverage));
        let skips = guides.each_ref().map(|g| g.as_ref().map(Guide::skips));
        let menus = guides.each_ref().map(|g| g.as_ref().map(Guide::take_menus));
        let reader = guides
            .each_ref()
            .map(|g| g.as_ref().map(Guide::reader_moves));
        let samples: Vec<Value> = samples
            .borrow()
            .iter()
            .map(|(turn, seat, x)| {
                let y = match &winner {
                    Some(w) => f32::from(u8::from(*w == *seat)),
                    None => 0.5,
                };
                let x: Vec<f32> = x.iter().map(|v| (v * 1e4).round() / 1e4).collect();
                json!({"turn": turn, "seat": seat, "y": y, "x": x})
            })
            .collect();
        let mut report = json!({"seed":seed,"pair":pair,"bots":bots,"winner":winner,"error":error,
            "transformer":trace.borrow().positions,"stats":stats,"belief":belief,"finishes":finishes,"coverage":coverage,"skips":skips,"menus":menus,"reader":reader,"samples":samples,"ms":start.elapsed().as_millis()});
        if record_hands {
            report["hands"] = json!(*hands.borrow());
        }
        if card_sampler.is_some() {
            report["cards"] = json!(*cards.borrow());
        }
        if let Some(mut trial) = intervention {
            trial["mulligans"] = json!(mulligans);
            report["opening"] = trial;
        }
        println!("{report}");
    }
    Ok(())
}
