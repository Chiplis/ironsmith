// Offline only. Each paired game starts at the actual spell choice.
use crate::{
    Agent, CardDefinition, GameState, Model, Rng, Seat, duel::Duel, interaction::Lists,
    position::Position,
};
use ironsmith::{
    ExecutionProgress, TriggerQueue, TurnRunner, TurnRunnerState,
    decision::{GameResult, LegalAction},
    game_state::Phase,
    run_priority_loop_with,
};
use serde_json::{Value, json};
#[derive(Clone)]
struct Root {
    pub g: GameState,
    pub moves: [LegalAction; 2],
}
fn outcome(r: GameResult, t: u32, a: &Agent<'_>) -> Result<Value, String> {
    let winner = match r {
        GameResult::Draw => None,
        GameResult::Winner(p) => Some(p.index()),
        _ => return Err("partial".into()),
    };
    Ok(
        json!({"winner":winner,"turn":t,"cycles":a.payments.cycle_breaks,"rejected":a.payments.rejected}),
    )
}
fn play(
    g: GameState,
    m: &Model,
    lists: &Lists,
    decks: &[Vec<CardDefinition>; 2],
    action: LegalAction,
    salt: u64,
) -> Result<Value, String> {
    let seat = g.turn.active_player.index();
    let mut a = Agent::new([Seat::Network(m); 2], salt, false);
    a.spells = true;
    a.lists = lists.clone();
    a.planner.load([&decks[0], &decks[1]]);
    a.prompts.trace = true;
    a.planner.forced = Some((seat, action));
    let state = match g.turn.phase {
        Phase::FirstMain => TurnRunnerState::FirstMainPriority,
        Phase::NextMain => TurnRunnerState::NextMainPriority,
        _ => return Err("phase".into()),
    };
    // The choice was made after entering main phase. Do not re-enter it
    // and fire beginning-of-main abilities twice.
    let mut d = Duel::new(g);
    d.runner = TurnRunner::from_state_for_sync(state);
    let mut queue = TriggerQueue::new();
    let result =
        run_priority_loop_with(&mut d.game, &mut queue, &mut a).map_err(|e| e.to_string())?;
    a.ready()?;
    if a.planner.forced.is_some() {
        return Err("missed root".into());
    }
    match result {
        ExecutionProgress::GameOver(r) => return outcome(r, d.game.turn.turn_number, &a),
        ExecutionProgress::Pending(_) => return Err("pending".into()),
        ExecutionProgress::Complete(()) => d.runner.priority_done(),
    }
    let cap = d.game.turn.turn_number + 150;
    while d.game.turn.turn_number < cap {
        crate::ramp::observe(&mut a, &d.game, d.game.turn.active_player);
        crate::prison::observe(&mut a, &d.game);
        crate::control::observe(&mut a, &d.game);
        crate::storm::observe(&mut a, &d.game);
        crate::burn::observe(&mut a, &d.game);
        crate::faeries::observe(&mut a, &d.game);
        crate::grave_plan::observe(&mut a, &d.game, d.game.turn.active_player);
        if matches!(
            d.runner.state(),
            TurnRunnerState::NextMain | TurnRunnerState::FirstMain
        ) {
            a.planner.observe(&d.game, &a.lists);
        }
        a.prompts.snapshot(&d.game);
        if let Some(r) = d.step(&mut a, true)? {
            return outcome(r, d.game.turn.turn_number, &a);
        }
    }
    Err("turn cap".into())
}
fn run(
    root: &Root,
    decks: &[Vec<CardDefinition>; 2],
    lists: &Lists,
    m: &Model,
    first: u64,
    count: u64,
) -> Value {
    let g = &root.g;
    let seat = g.turn.active_player.index();
    let defs = decks.iter().flatten().map(|c| (c.name(), c)).collect();
    let mut out = vec![];
    for n in first..first + count {
        let salt = Rng(0x187b0e357234d681u64 ^ (n.wrapping_mul(0x9e3779b97f4a7c15))).next();
        let roll = || -> Result<Value, String> {
            if g.hand_revealed_by_effect(g.players[1 - seat].id) {
                return Err("revealed opponent".into());
            }
            let start = crate::coach::sample_with_belief(g, lists, &defs, seat, Rng(salt), 1.)?;
            let before = Position::read(g, lists).ok_or("bad source")?.row();
            if Position::read(&start, lists).ok_or("bad target")?.row() != before {
                return Err("changed observation".into());
            }
            let base = play(start.clone(), m, lists, decks, root.moves[0].clone(), salt)?;
            let alt = play(start, m, lists, decks, root.moves[1].clone(), salt)?;
            Ok(json!({"base":base,"alt":alt}))
        };
        let mut row = roll().unwrap_or_else(|e| json!({"error":e}));
        row["salt"] = json!(salt);
        out.push(row);
    }
    json!(out)
}

use crate::{cards::Features, policy::Row, position};

/// A zero request lists the menus. Otherwise both selector indices
/// are one-based. A failed intervention must not get a training label.
#[derive(Clone)]
pub struct Comparison {
    index: usize,
    alternate: usize,
    first: u64,
    count: u64,
    visited: usize,
    menus: Vec<Value>,
    root: Option<std::rc::Rc<Root>>,
    error: Option<&'static str>,
}

impl Comparison {
    pub fn new(index: u64, alternate: u64, first: u64, count: u64) -> Result<Self, String> {
        if (index, alternate, first, count) != (0, 0, 0, 0)
            && (!(1..=1024).contains(&index)
                || !(1..=24).contains(&alternate)
                || !(1..=12).contains(&count)
                || first.checked_add(count).is_none())
        {
            return Err(
                "expected menu 1..1024, option 1..24 and 1..12 samples, or four zeros to enumerate"
                    .into(),
            );
        }
        Ok(Self {
            index: index as usize,
            alternate: alternate as usize,
            first,
            count,
            visited: 0,
            menus: vec![],
            root: None,
            error: None,
        })
    }
    pub fn observe(
        &mut self,
        g: &GameState,
        lists: &Lists,
        actions: &[&LegalAction],
        opts: &[(Row, i32)],
        profiles: &[Features],
        chosen: usize,
    ) -> usize {
        if (self.index > 0 && self.visited >= self.index)
            || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
            || !g.stack.is_empty()
            || !(2..=24).contains(&actions.len())
            || actions.len() != profiles.len()
            || opts.len() != profiles.len()
        {
            return chosen;
        }
        let Some(view) = Position::read(g, lists) else {
            return chosen;
        };
        self.visited += 1;
        if self.index > 0 && self.index != self.visited {
            return chosen;
        }
        let rows = opts.iter().map(|o| o.0).collect::<Vec<_>>();
        let cards = profiles.iter().map(position::encode).collect::<Vec<_>>();
        self.menus.push(json!([
            g.turn.active_player.index(),
            view.global,
            view.tokens,
            rows,
            cards,
            chosen
        ]));
        if self.index == 0 {
            return chosen;
        }
        let alt = self.alternate - 1;
        if alt >= actions.len()
            || chosen == alt
            || !matches!(actions[chosen], LegalAction::CastSpell { .. })
            || !matches!(actions[alt], LegalAction::CastSpell { .. })
        {
            self.error = Some("expected two distinct offered casts");
            return chosen;
        }
        self.root = Some(std::rc::Rc::new(Root {
            g: g.clone(),
            moves: [actions[chosen].clone(), actions[alt].clone()],
        }));
        alt
    }
    pub fn write(
        self,
        decks: &[Vec<CardDefinition>; 2],
        lists: &Lists,
        model: &Model,
        report: &mut Value,
    ) {
        report["positions"] = json!(self.menus);
        report["comparison"] = json!([self.index, self.alternate, self.first, self.count]);
        report["samples"] = json!([]);
        if self.index == 0 || !report["error"].is_null() {
            return;
        }
        if let Some(root) = self.root {
            report["samples"] = run(&root, decks, lists, model, self.first, self.count);
        } else {
            report["error"] = json!(self.error.unwrap_or("menu not reached"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        PlayerId, Subtype, Zone,
        finishers::tests::{compile, land, puzzle},
    };
    use ironsmith::CastingMethod;

    #[test]
    fn indices_cannot_wrap_or_silently_disable_the_trial() {
        assert!(Comparison::new(0, 0, 0, 0).is_ok());
        assert!(Comparison::new(1, 2, 1234, 12).is_ok());
        for (i, j, start, n) in [
            (0, 1, 0, 1),
            (1, 0, 0, 1),
            (1, 25, 0, 1),
            (1, 2, 1, 0),
            (1, 1, 0, 13),
            (2, 3, u64::MAX, 1),
        ] {
            assert!(Comparison::new(i, j, start, n).is_err());
        }
    }

    #[test]
    fn only_changes_the_selected_offered_cast_once() {
        let spells = [
            compile("First", "Mana cost: {U}\nType: Sorcery\nDraw a card."),
            compile(
                "Second",
                "Mana cost: {U}\nType: Creature — Bird\nPower/Toughness: 1/1\nFlying",
            ),
        ];
        let (mut g, d) = puzzle(&spells, &[land("Island", Subtype::Island)], &[]);
        g.turn.phase = Phase::FirstMain;
        g.turn.active_player = PlayerId::from_index(0);
        let lists = Lists::new([&d[0], &d[1]]);
        let acts = g.players[0]
            .hand
            .iter()
            .map(|&id| LegalAction::CastSpell {
                spell_id: id,
                from_zone: Zone::Hand,
                casting_method: CastingMethod::Normal,
            })
            .collect::<Vec<_>>();
        let refs = [&acts[0], &acts[1]];
        let opts = [([0.; 28], 0); 2];
        let profiles = [Features::new(), Features::new()];
        let pick = |c: &mut Comparison, menu: &[&LegalAction]| {
            c.observe(&g, &lists, menu, &opts, &profiles, 0)
        };
        let mut c = Comparison::new(2, 2, 10, 1).unwrap();
        assert_eq!(pick(&mut c, &refs), 0);
        assert_eq!(pick(&mut c, &refs), 1);
        assert_eq!(pick(&mut c, &refs), 0);
        assert_eq!(c.menus.len(), 1);
        assert_eq!(c.root.as_ref().unwrap().moves[0], acts[0]);
        assert_eq!(c.root.as_ref().unwrap().moves[1], acts[1]);
        let mut collect = Comparison::new(0, 0, 0, 0).unwrap();
        assert_eq!(pick(&mut collect, &refs), 0);
        assert_eq!(collect.menus, c.menus);
        assert!(collect.root.is_none());
        for alt in [1, 3] {
            let mut bad = Comparison::new(1, alt, 0, 1).unwrap();
            assert_eq!(pick(&mut bad, &refs), 0);
            assert!(bad.error.is_some() && bad.root.is_none());
        }
        let mut pass = Comparison::new(1, 2, 0, 1).unwrap();
        assert_eq!(pick(&mut pass, &[&acts[0], &LegalAction::PassPriority]), 0);
        assert!(pass.error.is_some() && pass.root.is_none());
    }
}
