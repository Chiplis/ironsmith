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

pub fn run(args: &[String]) -> Result<(), String> {
    let [file, left, right, checkpoint] = args else {
        return Err("head-to-head DECKS.json LEFT RIGHT V115.json".into());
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
    let model: &'static Model = Box::leak(Box::new(Model::load(checkpoint)?));
    if model.value.is_some() || model.combat.as_ref().is_some_and(|m| m.lookahead) {
        return Err("requires a public-state direct pilot".into());
    }
    ironsmith::game_loop::set_priority_analysis_bounded(true);
    ironsmith::game_loop::set_priority_analysis_bounded_proof_budget(0);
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
        for (i, &bot) in bots.iter().enumerate() {
            match bot {
                "v115" => (),
                "ironsmith" => guides[i] = Some(Guide::new(lists, PolicyKind::IronSmith)?),
                "ace" => guides[i] = Some(Guide::new(lists, PolicyKind::Ace)?),
                "guide-long" => guides[i] = Some(Guide::new(lists, PolicyKind::GuideLong)?),
                "basilisk" => guides[i] = Some(Guide::new(lists, PolicyKind::Basilisk)?),
                _ => seats[i] = Seat::Forge(forge::Profile::parse(bot).ok_or("unknown bot")?),
            }
        }
        let guides = Rc::new(guides);
        let mut agent = Agent::new(seats, 0, false);
        agent.spells = true;
        agent.planner.budget = Some(0);
        for (memory, deck) in agent.forge.iter_mut().zip(lists) {
            memory.register_deck(deck)
        }
        let hooks = guides.clone();
        agent.guide = Some(Rc::new(move |a, g, r, q, state, c| {
            if let Some(controller) = &hooks[c.player().index()] {
                controller.prepare(a, g, r, q, state, c)
            } else {
                a.port = None;
            }
        }));
        let (mut game, lists) = deal_format(seed, &decks, format);
        for def in linked.iter().flatten() {
            game.register_linked_face_definition(def);
        }
        game.set_random_seed(seed);
        let result = crate::duel::play((game, lists), &mut agent);
        let (winner, error) = match result {
            Ok(w) => (w, None),
            Err(e) => (None, Some(e)),
        };
        let stats = guides.each_ref().map(|g| g.as_ref().map(Guide::counts));
        let finishes = guides.each_ref().map(|g| g.as_ref().map(Guide::finishes));
        let coverage = guides.each_ref().map(|g| g.as_ref().map(Guide::coverage));
        println!(
            "{}",
            json!({"seed":seed,"pair":pair,"bots":bots,"winner":winner,"error":error,
            "stats":stats,"finishes":finishes,"coverage":coverage,"ms":start.elapsed().as_millis()})
        );
    }
    Ok(())
}
