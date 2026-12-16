//! Offline paired rollouts. Each world shares the opponent hand and both draw
//! orders between branches. Recheck the observation before accepting a pair.
use crate::{Agent, CardDefinition, Model, Rng, Seat, coach, deal_format, duel::Duel};
use ironsmith::{TurnRunnerState, decision::GameResult};
use serde_json::{Value, json};

fn advance(d: &mut Duel, a: &mut Agent<'_>) -> Result<Option<GameResult>, String> {
    if matches!(
        d.runner.state(),
        TurnRunnerState::FirstMain | TurnRunnerState::NextMain
    ) {
        a.planner.observe(&d.game, &a.lists);
    }
    a.prompts.snapshot(&d.game);
    d.step(a, true)
}

fn check(menus: &[Value], expected: &[Value], change: bool) -> Result<(), String> {
    let n = expected.len().checked_sub(1).ok_or("empty fork")?;
    if menus.len() <= n || menus[..n] != expected[..n] {
        return Err("different prefix".into());
    }
    let mut root = expected[n].clone();
    root["alt"] = json!(change);
    if menus[n] != root || menus[n + 1..].iter().any(|m| m["alt"] != false) {
        return Err("different intervention".into());
    }
    Ok(())
}

fn finish(
    mut d: Duel,
    mut a: Agent<'_>,
    expected: &[Value],
    change: bool,
) -> Result<Value, String> {
    a.prompts.probe = if change { expected.len() } else { 0 };
    let cap = 2 * (d.game.players[0].library.len() as u32 + 16) + d.game.turn.turn_number;
    let mut first = true;
    while d.game.turn.turn_number <= cap {
        let result = advance(&mut d, &mut a)?;
        if first {
            check(&a.prompts.menus, expected, change)?;
            first = false;
            // Subsequent choices use the v24 policy without generating alternatives.
            a.prompts.impact = false;
            a.prompts.probe = 0;
            a.prompts.trace = false;
        }
        if let Some(result) = result {
            return match result {
                GameResult::Winner(p) => {
                    Ok(json!({"winner":p.index(),"turn":d.game.turn.turn_number}))
                }
                GameResult::Draw => Ok(json!({"winner":null,"turn":d.game.turn.turn_number})),
                _ => Err("partial game".into()),
            };
        }
    }
    Err("continuation limit".into())
}

pub fn collect(
    decks: &[Vec<CardDefinition>; 2],
    fmt: &str,
    model: &Model,
    seed: u64,
    probe: usize,
    turn: u32,
    count: usize,
) -> Result<Value, String> {
    if !(1..=12).contains(&count) || probe == 0 || turn > 240 || model.impact.is_some() {
        return Err("invalid belief replay".into());
    }
    let (g, lists) = deal_format(seed, decks, fmt);
    let mut d = Duel::new(g);
    let mut a = Agent::new([Seat::Network(model); 2], seed, false);
    a.lists = lists;
    a.planner.load([&decks[0], &decks[1]]);
    a.spells = true;
    a.prompts.trace = true;
    a.prompts.impact = true;
    let defs = decks.iter().flatten().map(|c| (c.name(), c)).collect();
    while d.game.turn.turn_number <= turn {
        let before = (d.game.turn.turn_number == turn).then(|| (d.clone(), a.clone()));
        let result = advance(&mut d, &mut a)?;
        if a.prompts.menus.len() >= probe {
            let (prior, bot) = before.ok_or("wrong fork turn")?;
            let expected = &a.prompts.menus[..probe];
            let menu = expected.last().ok_or("missing menu")?;
            let seat = menu["p"]
                .as_u64()
                .filter(|&s| s < 2)
                .ok_or("unknown actor")? as usize;
            let mut rng = Rng(seed ^ (probe as u64).wrapping_mul(0x9e3779b97f4a7c15) ^ 0x2601);
            let mut worlds = vec![];
            for i in 0..count {
                let salt = rng.next();
                let weight = [1., 1.75, 0.75, 1.25][i % 4];
                let try_world = || -> Result<Value, String> {
                    let mut start = prior.clone();
                    start.game = coach::sample_with_belief(
                        &prior.game,
                        &bot.lists,
                        &defs,
                        seat,
                        Rng(salt),
                        weight,
                    )?;
                    let base = finish(start.clone(), bot.clone(), expected, false)?;
                    let alt = finish(start, bot.clone(), expected, true)?;
                    Ok(json!({"base":base,"alt":alt,"error":null}))
                };
                let mut row = try_world().unwrap_or_else(|e| json!({"error":e}));
                row["salt"] = json!(salt);
                row["interaction_weight"] = json!(weight);
                worlds.push(row);
            }
            return Ok(json!({"menu":menu,"worlds":worlds,"error":null}));
        }
        if result.is_some() {
            break;
        }
    }
    Err("missed fork".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_unchanged_prefix_and_only_one_intervention() {
        let m = json!({"alt":false,"row":[3],"p":0});
        let mut alt = m.clone();
        alt["alt"] = json!(true);
        let expected = [m.clone(), m.clone()];
        assert!(check(&expected, &expected, false).is_ok());
        assert!(check(&[m.clone(), alt.clone()], &expected, true).is_ok());
        assert!(check(&[alt.clone(), alt.clone()], &expected, true).is_err());
        assert!(check(&[m, alt.clone(), alt], &expected, true).is_err());
        assert!(check(&[], &expected, false).is_err());
    }
}
