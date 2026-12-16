//! Counterfactual root search and terminal labels. Roll full continuations
//! even when the selected evaluation horizon ends with a live board.
use crate::{
    duel::Duel,
    horizon_lab::{Puzzle, position},
    unified::{Menu, Study},
    *,
};
use ironsmith::decision::GameResult;
use serde_json::{Value, json};

fn balance(g: &GameState, i: usize) -> i32 {
    let mut n = g.players[i].life * 3 + g.players[i].hand.len() as i32 * 3;
    for &id in &g.battlefield {
        if g.is_face_down(id) {
            continue;
        }
        if let Some(o) = g.object(id)
            && g.controller_of(o).index() == i
        {
            if o.is_creature() {
                n += 2
                    + g.calculated_power(id).unwrap_or(0)
                    + g.calculated_toughness(id).unwrap_or(0)
                    + i32::from(academy::payoff(o));
            } else if o.is_land() {
                n += 1;
            }
        }
    }
    n
}
struct ResultRow {
    label: Value,
    menu: Option<Menu>,
}
fn roll(
    l: &Puzzle,
    m: &Model,
    rival: &Model,
    depth: u32,
    teach: bool,
    force: Option<usize>,
) -> Result<ResultRow, String> {
    let mut a = Agent::predictor(rival, &l.lists);
    a.seats[l.seat] = Seat::Network(m);
    a.spells = true;
    a.prompts.trace = true;
    a.planner.load([&l.decks[0], &l.decks[1]]);
    if teach {
        a.study = Some(Box::new(Study {
            request: Some((l.seat, l.kind)),
            force,
            ..Study::default()
        }));
    }
    let mut d = Duel::new(l.game.clone());
    let mut threat = None;
    let mut evaluation = None;
    let mut outcome = None;
    let start = l.game.turn.turn_number;
    let mut cutoff = start + depth;
    while d.game.turn.turn_number - start < 64 {
        let before = d.game.turn.turn_number;
        let enemy = d.game.turn.active_player.index() != l.seat;
        a.prompts.snapshot(&d.game);
        let result = d.step(&mut a, true)?;
        let g = &d.game;
        if let Some(menu) = a.study.as_ref().and_then(|t| t.first.as_ref()) {
            cutoff = menu.turn + depth;
            if threat.is_none() && (result.is_some() || (enemy && g.turn.turn_number != before)) {
                threat = Some((
                    menu.life - g.players[l.seat].life >= 3,
                    menu.creatures.iter().any(|id| !g.battlefield.contains(id)),
                ));
            }
        }
        if let Some(r) = result {
            let value = match r {
                GameResult::Winner(p) => {
                    if p.index() == l.seat {
                        1.0
                    } else {
                        0.0
                    }
                }
                GameResult::Draw => 0.5,
                _ => return Err("partial outcome".into()),
            };
            outcome = Some(value);
            evaluation.get_or_insert(2. * value - 1.);
            break;
        }
        if evaluation.is_none() && g.turn.turn_number >= cutoff {
            let diff = balance(g, l.seat) - balance(g, l.seat ^ 1);
            evaluation = Some((diff as f32 / 32.).tanh() as f64);
        }
    }
    let win = outcome.ok_or("unfinished rollout")?;
    let menu = a.study.and_then(|s| s.first);
    if teach && menu.is_some() && threat.is_none() {
        return Err("missing threat window".into());
    }
    let events = &a.events[l.seat];
    Ok(ResultRow {
        menu,
        label: json!({"win":win,"search":evaluation.unwrap(),"threat":threat,"turns":d.game.turn.turn_number-start+1,"finished_in_window":d.game.turn.turn_number<cutoff,"changes":(["unified_resource","unified_defense","unified_target"].map(|k|events.get(k).copied().unwrap_or(0)))}),
    })
}
fn simulate(l: &Puzzle, m: &Model, rival: &Model, seed: u64, teach: bool) -> Result<Value, String> {
    let depth = 5 + (seed / 3 % 4) as u32;
    let mut out = roll(l, m, rival, depth, teach, None)?;
    let mut row = json!({"seed":seed,"kind":l.kind,"depth":depth,"base":out.label});
    if let Some(menu) = out.menu.take() {
        if menu.turn != l.game.turn.turn_number {
            return Ok(row);
        }
        let mut labels = vec![];
        for i in 0..menu.rows.len() {
            if i == menu.pick {
                labels.push(out.label.clone());
                continue;
            }
            let alt = roll(l, m, rival, depth, true, Some(i))?;
            let next = alt.menu.ok_or("lost forced decision")?;
            if next.rows != menu.rows || next.pick != i || next.turn != menu.turn {
                return Err("decision replay mismatch".into());
            }
            labels.push(alt.label);
        }
        row["x"] = json!(menu.rows.iter().map(|v| v.as_slice()).collect::<Vec<_>>());
        row["pick"] = json!(menu.pick);
        row["labels"] = json!(labels);
    }
    Ok(row)
}
pub fn run(args: &[String]) -> Result<(), String> {
    let [mode, model, opponent, first, count] = args else {
        return Err("unified (teach|forecast|test) model opponent first count".into());
    };
    if !matches!(mode.as_str(), "teach" | "forecast" | "test") {
        return Err("unknown study mode".into());
    }
    let teach = mode != "test";
    let m = Model::load(model)?;
    if teach && (m.horizon.is_some() || m.academy.is_some() || m.unified.is_some()) {
        return Err("expected base teacher".into());
    }
    let rival = Model::load(opponent)?;
    let swift = academy_lab::swift()?;
    let start = first.parse::<u64>().map_err(|e| e.to_string())?;
    let count = count.parse::<u64>().map_err(|e| e.to_string())?;
    for seed in start..start.checked_add(count).ok_or("seed range")? {
        let l = position(seed, mode != "teach", &swift);
        println!("{}", simulate(&l, &m, &rival, seed, teach)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn five_through_eight_turn_probes_reach_terminal_results_and_preserve_the_original_line() {
        let m = crate::finishers::tests::test_model("sequences", "lines-v1");
        let swift = academy_lab::swift().unwrap();
        let mut depths = [false; 4];
        let mut kinds = [false; 3];
        for seed in 0..24 {
            let l = position(seed, false, &swift);
            let trace = simulate(&l, &m, &m, seed, true).unwrap();
            let play = simulate(&l, &m, &m, seed, false).unwrap();
            assert_eq!(trace["base"]["win"], play["base"]["win"]);
            assert_eq!(trace["base"]["turns"], play["base"]["turns"]);
            assert!(play.get("x").is_none());
            if let Some(labels) = trace["labels"].as_array() {
                assert_eq!(labels.len(), trace["x"].as_array().unwrap().len());
                assert_eq!(
                    labels[trace["pick"].as_u64().unwrap() as usize],
                    trace["base"]
                );
                for v in labels {
                    assert!(v["win"].is_number() && v["search"].is_number());
                    assert_eq!(v["threat"].as_array().unwrap().len(), 2);
                }
                depths[trace["depth"].as_u64().unwrap() as usize - 5] = true;
                kinds[l.kind] = true;
            }
        }
        assert!(depths.into_iter().all(|b| b) && kinds.into_iter().all(|b| b));
    }
}
