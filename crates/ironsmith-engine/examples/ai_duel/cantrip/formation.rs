//! Whole-declaration alternatives in a freshly sampled combat phase.
use super::{FLOW, GameState, Node, ObjectId, PlayerId, port::Item};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
enum Rule {
    Teacher,
    First(usize),
    All,
    None,
    Trades,
    Survive,
    Race,
}

pub(super) struct Declaration {
    seat: usize,
    attack: bool,
    rule: Rule,
    pub(super) active: bool,
    pub(super) steps: Vec<Value>,
    assigned: BTreeSet<ObjectId>,
}

impl Declaration {
    pub(super) fn accepts(&self, p: PlayerId, menu: &[Item]) -> bool {
        self.active
            && self.seat == p.index()
            && !menu.is_empty()
            && menu.iter().all(|item| {
                matches!(
                    (self.attack, item),
                    (true, Item::Attack(..)) | (false, Item::Block(..))
                )
            })
    }
    pub(super) fn pick(&mut self, g: &GameState, menu: &[Item], base: usize, row: Value) -> usize {
        let stats = |id| {
            g.object(id)
                .map(|o| (o.power().unwrap_or(0), o.toughness().unwrap_or(0)))
                .unwrap_or_default()
        };
        let choice = match (self.rule, menu[0]) {
            (Rule::Teacher, _) => base,
            (Rule::First(i), _) => {
                if self.steps.is_empty() && i < menu.len() {
                    i
                } else {
                    base
                }
            }
            (Rule::None, _) => 0,
            (rule, Item::Attack(id, _)) => {
                let (power, tough) = stats(id);
                let mut enemy = g.battlefield.iter().copied().filter(|&b| {
                    !g.is_tapped(b)
                        && g.object(b).is_some_and(|o| {
                            o.is_creature() && g.controller_of(o).index() != self.seat
                        })
                });
                let go = match rule {
                    Rule::All => true,
                    Rule::Trades => {
                        power > 0
                            && !enemy
                                .any(|b| stats(b).0 >= tough && stats(b).1 > power)
                    }
                    Rule::Survive => power > 0 && !enemy.any(|b| stats(b).0 >= tough),
                    Rule::Race => power >= 2 || base == 1,
                    _ => unreachable!(),
                };
                usize::from(go)
            }
            (rule, Item::Block(id, _)) => {
                let (power, tough) = stats(id);
                menu.iter()
                    .enumerate()
                    .filter_map(|(i, item)| {
                        let &Item::Block(_, Some(enemy)) = item else {
                            return None;
                        };
                        let (attack, health) = stats(enemy);
                        let trade = power >= health;
                        let lives = tough > attack;
                        let allowed = match rule {
                            Rule::All => true,
                            Rule::Trades => trade || lives,
                            Rule::Survive => lives,
                            Rule::Race => trade,
                            _ => unreachable!(),
                        };
                        allowed
                            .then_some(((!self.assigned.contains(&enemy), attack, trade, lives), i))
                    })
                    .max()
                    .map_or(0, |(_, i)| i)
            }
            _ => base,
        };
        if let Item::Block(_, Some(enemy)) = menu[choice] {
            self.assigned.insert(enemy);
        }
        self.steps.push(json!({"row":row,"pick":choice}));
        choice
    }
}

impl Node<'_> {
    pub(super) fn formation(&self, through: u64) -> Result<Value, String> {
        let seat = self.row["actor"].as_u64().ok_or("missing actor")? as usize;
        let turn = self.row["turn"].as_u64().ok_or("missing turn")?;
        let attack = match self.row["ask"].as_str() {
            Some("DeclareAttackers") => true,
            Some("DeclareBlockers") => false,
            _ => return Err("not a combat menu".into()),
        };
        let count = self.row["x"]
            .as_str()
            .and_then(|s| s.get(8..10))
            .and_then(|s| usize::from_str_radix(s, 16).ok())
            .ok_or("missing menu")?;
        if !self.limited || through > 3 || count < 2 {
            return Err("invalid sampled combat".into());
        }
        let mut arms = Vec::new();
        let mut rules = vec![Rule::Teacher];
        for i in (0..count).filter(|&i| self.row["base"] != i).take(6) {
            rules.push(Rule::First(i));
        }
        let mut seen = BTreeSet::new();
        let mut i = 0;
        while i < rules.len() {
            let rule = rules[i];
            i += 1;
            let mut child = self.clone();
            FLOW.with(|f| {
                f.borrow_mut().declaration = Some(Declaration {
                    seat,
                    attack,
                    rule,
                    active: true,
                    steps: vec![],
                    assigned: BTreeSet::new(),
                })
            });
            // The root itself is included in the script. The hook only
            // applies it after the accepted prefix and within this step.
            let result = child.advance_to(None, 0, Some(turn + through));
            let script = FLOW.with(|f| f.borrow_mut().declaration.take()).unwrap();
            if let Err(e) = result {
                if arms.is_empty() {
                    return Err(e);
                }
                continue;
            }
            if script.steps.is_empty()
                || script.steps.len() > 64
                || script.steps[0]["row"]["x"] != self.row["x"]
            {
                return Err("combat root changed".into());
            }
            if i == 1 && script.steps.len() > 1 {
                rules.extend([
                    Rule::All,
                    Rule::None,
                    Rule::Trades,
                    Rule::Survive,
                    Rule::Race,
                ]);
            }
            let key: Vec<_> = script.steps.iter().map(|s| s["pick"].as_u64()).collect();
            if !seen.insert(key) {
                continue;
            }
            let state = child.projection(seat as u8)?;
            arms.push(json!({"steps":script.steps,"state":state}));
        }
        Ok(json!(arms))
    }
}
