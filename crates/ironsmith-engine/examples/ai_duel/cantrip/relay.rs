//! Rehearse a follow-up later in the same turn on a conditioned fork.
use super::{FLOW, GameState, Node, PlayerId, port::Item};
use serde_json::{Value, json};

/// In a sampled turn, execute a prefix of the acting seat's own choices.
/// Only that player's encoded observations may enter a candidate path.
pub(super) struct Script {
    seat: usize,
    turn: u64,
    moves: Vec<usize>,
    trace: Vec<Value>,
    invalid: bool,
}

impl Script {
    pub(super) fn tracking(&self, g: &GameState, player: PlayerId) -> bool {
        self.seat == player.index()
            && u64::from(g.turn.turn_number) == self.turn
            && self.trace.len() < 8
            && !self.invalid
    }

    pub(super) fn next(&mut self, row: Value, items: &[Item], base: usize) -> usize {
        let i = self.moves.get(self.trace.len()).copied().unwrap_or(base);
        self.trace.push(row);
        if i >= items.len() {
            self.invalid = true;
            return base;
        }
        i
    }
}

pub(super) struct Trace {
    seat: usize,
    turn: u64,
    width: usize,
    rows: Vec<Value>,
    candidates: Vec<usize>,
    chosen: Option<usize>,
    applied: bool,
}

impl Trace {
    pub(super) fn tracking(&self, g: &GameState, p: PlayerId) -> bool {
        p.index() == self.seat
            && u64::from(g.turn.turn_number) == self.turn
            && self.candidates.is_empty()
            && self.rows.len() < 6
    }

    pub(super) fn next(&mut self, row: Value, items: &[Item], base: usize) -> usize {
        self.rows.push(row);
        self.candidates = items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                if i == base {
                    return None;
                }
                match item {
                    Item::Cast(..)
                    | Item::CastVia(..)
                    | Item::Land(..)
                    | Item::LandBack(..)
                    | Item::Activate(..)
                    | Item::Target(..)
                    | Item::Mode(..)
                    | Item::Card(..)
                    | Item::Attack(..)
                    | Item::Block(..)
                    | Item::Yes(..) => Some(i),
                    _ => None,
                }
            })
            .take(self.width)
            .collect();
        if let Some(i) = self.chosen
            && self.candidates.contains(&i)
        {
            self.applied = true;
            return i;
        }
        base
    }
}

impl Node<'_> {
    pub(super) fn beam(&self, paths: Vec<Vec<usize>>, through: u64) -> Result<Value, String> {
        let seat = self.row["actor"].as_u64().ok_or("missing player")? as usize;
        let turn = self.row["turn"].as_u64().ok_or("missing turn")?;
        if !self.limited
            || !(1..=12).contains(&paths.len())
            || through > 4
            || paths.iter().any(|p| !(1..=9).contains(&p.len()))
        {
            return Err("invalid beam request".into());
        }
        let mut results = Vec::new();
        for path in paths {
            let mut child = self.clone();
            FLOW.with(|f| {
                f.borrow_mut().script = Some(Script {
                    seat,
                    turn,
                    moves: path[1..].to_vec(),
                    trace: Vec::new(),
                    invalid: false,
                })
            });
            let result = child.advance_to(Some(path[0]), 0, Some(turn + through));
            let script = FLOW.with(|f| f.borrow_mut().script.take().unwrap());
            // A different opponent response may invalidate an individual
            // plan. Discard just that plan, preserving the paired baseline.
            if let Err(error) = result {
                results.push(json!({"error":error}));
            } else if script.invalid || script.moves.len() > script.trace.len() {
                results.push(json!({"error":"unreachable path"}));
            } else {
                results.push(json!({"state":child.projection(seat as u8)?, "trace":script.trace}));
            }
        }
        Ok(json!(results))
    }

    pub(super) fn relay(
        &self,
        moves: &[usize],
        through: u64,
        width: usize,
    ) -> Result<Value, String> {
        let seat = self.row["actor"].as_u64().ok_or("not a decision")? as usize;
        let turn = self.row["turn"].as_u64().ok_or("missing turn")?;
        if !self.limited
            || !(2..=8).contains(&moves.len())
            || !(1..=4).contains(&width)
            || through > 3
        {
            return Err("invalid relay search".into());
        }
        let probe = |choice, chosen| -> Result<(Trace, Value), String> {
            let mut child = self.clone();
            FLOW.with(|f| {
                f.borrow_mut().relay = Some(Trace {
                    seat,
                    turn,
                    width,
                    chosen,
                    rows: Vec::new(),
                    candidates: Vec::new(),
                    applied: false,
                })
            });
            let outcome = child.advance_to(Some(choice), 0, Some(turn + through));
            let trace = FLOW.with(|f| f.borrow_mut().relay.take().unwrap());
            outcome?;
            Ok((trace, child.projection(seat as u8)?))
        };
        let mut arms = Vec::new();
        for &choice in moves {
            let (teacher, baseline) = probe(choice, None)?;
            let mut states = vec![baseline];
            let mut picks = Vec::new();
            for &next in &teacher.candidates {
                if let Ok((tr, state)) = probe(choice, Some(next))
                    && tr.applied
                    && tr.rows == teacher.rows
                {
                    states.push(state);
                    picks.push(next);
                }
            }
            let path = if picks.is_empty() {
                vec![]
            } else {
                teacher.rows
            };
            arms.push(json!({"path":path,"picks":picks,"states":states}));
        }
        Ok(json!(arms))
    }
}
