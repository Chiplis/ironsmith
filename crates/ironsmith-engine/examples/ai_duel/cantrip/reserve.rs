//! Simulate leaving mana untapped for interaction during the opponent's turn.
use super::{FLOW, GameState, Node, PlayerId, port::Item};
use ironsmith::game_state::{Phase, Step};
use serde_json::{Value, json};

pub(super) struct Plan {
    seat: usize,
    turn: u64,
    pub(super) steps: Vec<Value>,
    // Names chosen from the acting hand before sampling. Ordinary reserve
    // uses None and keeps the original main-phase pass rule.
    defer: Option<Vec<String>>,
}

impl Plan {
    pub(super) fn intercept(
        &self,
        g: &GameState,
        p: PlayerId,
        menu: &[Item],
        base: usize,
    ) -> Option<usize> {
        if self.seat != p.index()
            || u64::from(g.turn.turn_number) != self.turn
            || g.turn.active_player != p
            || !g.stack.is_empty()
            || !matches!(menu[base], Item::Cast(..) | Item::CastVia(..))
        {
            return None;
        }
        if let Some(names) = &self.defer {
            if matches!(
                g.turn.step,
                Some(Step::DeclareAttackers | Step::DeclareBlockers)
            ) {
                return None;
            }
            let delayed = |item: &Item| match *item {
                Item::Cast(id) | Item::CastVia(id, _) => g
                    .object(id)
                    .map(|o| names.iter().any(|n| n == o.name.as_str())),
                _ => None,
            };
            if delayed(&menu[base]) != Some(true) {
                return None;
            }
            if let Some(i) = menu
                .iter()
                .position(|v| matches!(v, Item::Land(..) | Item::LandBack(..)))
                .or_else(|| menu.iter().position(|v| delayed(v) == Some(false)))
            {
                return Some(i);
            }
        } else if !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain) {
            return None;
        }
        menu.iter().position(|v| matches!(v, Item::Pass))
    }
}

impl Node<'_> {
    pub(super) fn reserve(
        &self,
        moves: &[usize],
        through: u64,
        defer: Option<Vec<String>>,
    ) -> Result<Value, String> {
        let seat = self.row["actor"].as_u64().ok_or("missing player")? as usize;
        let turn = self.row["turn"].as_u64().ok_or("missing turn")?;
        if !self.limited
            || self.row["ask"] != "Priority"
            || moves.len() != 2
            || moves[0] == moves[1]
            || self.row["base"] != moves[0]
            || defer.as_ref().is_some_and(|v| v.is_empty() || v.len() > 32)
            || !(1..=3).contains(&through)
        {
            return Err("invalid reserve request".into());
        }
        let mut ordinary = self.clone();
        ordinary.advance_to(Some(moves[0]), 0, Some(turn + through))?;
        let mut delayed = self.clone();
        FLOW.with(|f| {
            f.borrow_mut().reserve = Some(Plan {
                seat,
                turn,
                steps: Vec::new(),
                defer,
            })
        });
        let result = delayed.advance_to(Some(moves[1]), 0, Some(turn + through));
        // Take the script back even on failed branches. Nothing from a
        // forecast is allowed to change subsequent trials or the live duel.
        let plan = FLOW.with(|f| f.borrow_mut().reserve.take().unwrap());
        result?;
        let states = [
            ordinary.projection(seat as u8)?,
            delayed.projection(seat as u8)?,
        ];
        Ok(json!({"states":states, "steps":plan.steps}))
    }
}
