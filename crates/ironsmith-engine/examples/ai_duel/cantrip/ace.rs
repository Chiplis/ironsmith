//! Compare broad proposals once, then spend independent samples on the
//! strongest proposals only. A failed replay eliminates just that line.
use super::race::Evidence;
use super::*;

struct Proposal {
    choice: usize,
    next: Vec<Pick>,
    evidence: Evidence,
}

pub(super) fn candidates(student: &Student, g: &GameState, m: &Menu, limit: usize) -> Vec<usize> {
    let first = m.items[m.base];
    let mut choices = alternatives(g, m);
    if !matches!(
        first,
        Item::Activate(..) | Item::Pass | Item::Cast(_) | Item::CastVia(..)
    ) {
        return choices;
    }
    // The pilot can miss actions with no opposing creature on the field,
    // and a proposed activation may be worse than saving its cost.
    let main = g.turn.step.is_none() && g.turn.active_player == m.actor && g.stack.is_empty();
    let save = main && cast(first) && timing(student.timing, g, m, first) < 0.36;
    let mut seen = BTreeSet::new();
    let key = |item| match item {
        Item::Cast(id) => g.object(id).map(|o| (o.name.to_string(), 0)),
        Item::Activate(id, i) => g.object(id).map(|o| (o.name.to_string(), 1 + i)),
        Item::CastVia(id, w) => g.object(id).map(|o| (o.name.to_string(), 256 + w as usize)),
        _ => None,
    };
    for &i in std::iter::once(&m.base).chain(&choices) {
        seen.insert(key(m.items[i]));
    }
    for (i, &item) in m.items.iter().enumerate() {
        if (main && (cast(item) || matches!(item, Item::Activate(..)))
            || (item == Item::Pass && (save || matches!(first, Item::Activate(..)))))
            && seen.insert(key(item))
        {
            choices.push(i);
        }
    }
    {
        let s = student.timing;
        choices
            .sort_by(|&a, &b| timing(s, g, m, m.items[b]).total_cmp(&timing(s, g, m, m.items[a])));
    }
    choices.truncate(limit);
    choices
}

// Ordinary blockers can stop the largest attacks. Use zero blockers for
// the optimistic bound (evasion, trample). Both policies verify proposals
// against the engine before committing to a joint declaration.
pub(super) fn attacks_for_lethal(
    g: &GameState,
    actor: PlayerId,
    ctx: &AttackersContext,
    blockers: usize,
    include: impl Fn(ObjectId) -> bool,
) -> bool {
    let mut power: Vec<_> = ctx
        .attacker_options
        .iter()
        .filter(|o| o.must_attack || include(o.creature))
        .map(|o| i64::from(g.calculated_power(o.creature).unwrap_or(0).max(0)))
        .collect();
    power.sort_unstable_by(|a, b| b.cmp(a));
    power.into_iter().skip(blockers).sum::<i64>() >= i64::from(g.players[actor.index() ^ 1].life)
}

impl Root {
    pub(super) fn race(
        &mut self,
        live: &GameState,
        m: &Menu,
        choices: &[usize],
        horizon: u32,
        stats: &mut Stats,
    ) -> usize {
        let mut rng = Rng(m.view ^ 0xa84d_201b_e292_9157);
        let defs = self
            .policy
            .defs
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        let rates = self.opposing_rates();
        let evidence = coach::Evidence::at(&self.duel.game, &self.agent.lists, self.actor.index());
        let _settings = crate::planner::AnalysisSettings::enter();
        let mut lines = Vec::<Proposal>::new();
        let prior = self.policy.ace.as_ref().unwrap().timing;
        let bias = |i: usize| {
            0.05 * (timing(prior, live, m, m.items[i]) - timing(prior, live, m, m.items[m.base]))
        };
        // Scope the prior to this exact visible menu, even after a
        // reveal or a draw that happened after the replay checkpoint.
        let mut worlds = 0;
        let mut finish: Option<(usize, Vec<Pick>)> = None;
        let knobs = self.policy.knobs;
        let confirm = knobs.worlds;
        for _ in 0..confirm + 2 {
            let salt = rng.next();
            let Ok(mut sample) = coach::sample_visible(
                &self.duel.game,
                &self.agent.lists,
                &defs,
                self.actor.index(),
                Rng(salt),
                1.,
                rates.as_ref(),
                true,
                Some(&evidence),
            ) else {
                continue;
            };
            sample.set_random_seed(salt ^ 0x8b52_1f39_411c_cede);
            let evaluate = |choice: usize, next: &[Pick]| {
                let mut path = self.prefix.clone();
                path.push((m.clone(), choice));
                path.extend(next.iter().cloned());
                self.rollout(&sample, &path, horizon)
            };
            let Some(Rollout {
                value: base,
                next: follow,
                ..
            }) = evaluate(m.base, &[])
            else {
                continue;
            };
            stats.scores += 1;
            worlds += 1;
            // A pilot can also win a simulation by relying on a poor block.
            // Prefer damage that survives ordinary blocks, but only after
            // two independent replays actually win before the turn changes.
            if let Some((choice, next)) = finish.take()
                && let Some(replay) = evaluate(choice, &next)
            {
                stats.scores += 1;
                if replay.won_this_turn {
                    stats.changes += u32::from(choice != m.base);
                    self.pending.extend(next);
                    return choice;
                }
            }
            if worlds == 1 {
                for &choice in choices {
                    let (score, next) = if choice == m.base {
                        (base, follow.clone())
                    } else if let Some(result) = evaluate(choice, &[]) {
                        stats.scores += 1;
                        (result.value, result.next)
                    } else {
                        continue;
                    };
                    if worlds == 1 && let Some(super::Teacher::Ace(q)) = stats.teacher.as_mut() {
                        if !q.iter().any(|&(c, _)| c == choice) {
                            q.push((choice, score));
                        }
                    } else if worlds == 1 {
                        stats.teacher = Some(super::Teacher::Ace(vec![(choice, score)]));
                    }
                    let mut offer = |value, next| {
                        let mut ev = Evidence::default();
                        ev.add(base, adjust(value, bias(choice)));
                        if ev.rank() >= 0.005 {
                            lines.push(Proposal {
                                choice,
                                next,
                                evidence: ev,
                            });
                        }
                    };
                    offer(score, vec![]);
                    // Price spell + target and paired combat moves together.
                    if let Some(menu) = next
                        && continuation(menu.items[menu.base])
                        && (cast(m.items[choice])
                            || combat(m.items[choice])
                            || matches!(m.items[choice], Item::Activate(..)))
                    {
                        for i in (0..menu.items.len()).filter(|&i| i != menu.base).take(4) {
                            let pick = vec![(menu.clone(), i)];
                            if let Some(Rollout { value, .. }) = evaluate(choice, &pick) {
                                stats.scores += 1;
                                offer(value, pick);
                            }
                        }
                    }
                }
                // A group attack can be lethal even when sending one
                // additional creature at a time loses material.
                for (choice, next, lethal) in self.attack_plans(m, &sample) {
                    if let Some(replay) = evaluate(choice, &next) {
                        stats.scores += 1;
                        if lethal && replay.won_this_turn {
                            finish = Some((choice, next));
                            continue;
                        }
                        let score = replay.value;
                        let mut ev = Evidence::default();
                        ev.add(base, score);
                        if ev.rank() >= 0.005 {
                            lines.push(Proposal {
                                choice,
                                next,
                                evidence: ev,
                            });
                        }
                    }
                }
            } else {
                lines.retain_mut(|line| {
                    let Some(Rollout { value, .. }) = evaluate(line.choice, &line.next) else {
                        return false;
                    };
                    stats.scores += 1;
                    line.evidence.add(base, adjust(value, bias(line.choice)));
                    line.evidence.rank() > 0.
                });
            }
            lines.sort_by(|a, b| b.evidence.rank().total_cmp(&a.evidence.rank()));
            // Halve toward one finalist; with more worlds keep two longer.
            lines.truncate(if worlds == 1 {
                knobs.keep
            } else if worlds + 1 < confirm {
                knobs.keep.min(2)
            } else {
                1
            });
            if finish.is_some() {
                continue;
            }
            let Some(leader) = lines.first() else { break };
            if worlds >= confirm || (worlds == confirm - 1 && leader.evidence.rank() >= 0.09) {
                if leader.evidence.confirmed()
                    || (knobs.manual & TUNED_CONFIRMATION != 0
                        && worlds >= 3
                        && leader.evidence.rank() >= 0.012)
                {
                    stats.changes += u32::from(leader.choice != m.base);
                    self.pending.extend(leader.next.iter().cloned());
                    return leader.choice;
                }
                break;
            }
        }
        m.base
    }
}

impl Root {
    fn attack_plans(&self, m: &Menu, sample: &GameState) -> Vec<(usize, Vec<Pick>, bool)> {
        let Window::Attack(ctx) = &self.window else {
            return vec![];
        };
        if !self.prefix.is_empty() || !matches!(m.items[m.base], Item::Attack(..)) {
            return vec![];
        }
        let optional: Vec<_> = ctx
            .attacker_options
            .iter()
            .filter(|o| !o.must_attack)
            .collect();
        if !(3..=20).contains(&optional.len()) {
            return vec![];
        }
        let mut d = Duel::new(sample.clone());
        d.runner = self.duel.runner.clone();
        d.queue = self.duel.queue.clone();
        let Ok(plan) = d.plan_attackers(&mut self.agent.clone(), ctx, true) else {
            return vec![];
        };
        let in_plan = |id| plan.iter().any(|a| a.creature == id);
        // Screen for a possible finish. Assume each untapped creature
        // stops the largest remaining attacker. The replays above still
        // resolve block restrictions, combat effects and responses.
        let blockers = sample
            .battlefield
            .iter()
            .filter(|&&id| {
                !sample.is_tapped(id)
                    && sample
                        .object(id)
                        .is_some_and(|o| o.is_creature() && sample.controller_of(o) != self.actor)
            })
            .count();
        let enough = |all: bool| {
            attacks_for_lethal(sample, self.actor, ctx, blockers, |id| all || in_plan(id))
        };
        let mut plans = vec![];
        for send in [true, false] {
            let changes = optional
                .iter()
                .filter(|o| in_plan(o.creature) != send)
                .count();
            let lethal = send && changes > 0 && enough(true) && !enough(false);
            if changes < 2 && !lethal {
                continue;
            }
            let rest = optional
                .iter()
                .skip(1)
                .map(|o| {
                    let id = o.creature;
                    let mut follow = m.clone();
                    follow.items = vec![Item::Attack(id, false), Item::Attack(id, true)];
                    follow.base = usize::from(in_plan(id));
                    (follow, usize::from(send))
                })
                .collect();
            plans.push((usize::from(send), rest, lethal));
        }
        plans
    }
}

use super::ace_value::{Model, Side};
use ironsmith::game_state::Phase;
use std::sync::OnceLock;
type Timing = BTreeMap<String, f32>;
static TIMING: OnceLock<Result<Timing, String>> = OnceLock::new();
pub(crate) struct Student {
    evaluator: &'static Model,
    timing: &'static Timing,
}

fn adjust(score: f32, bias: f32) -> f32 {
    // A prior can break a close call but must not reverse a forced result.
    if score == 0. || score == 1. {
        score
    } else {
        (score + bias).clamp(0.001, 0.999)
    }
}

fn timing(table: &Timing, g: &GameState, m: &Menu, item: Item) -> f32 {
    let (kind, id) = match item {
        Item::Cast(id) => ("Cast", id),
        Item::Activate(id, _) => ("Activate", id),
        _ => return 0.5,
    };
    if g.is_face_down(id) {
        return 0.5;
    }
    if !g.battlefield.contains(&id)
        && !g.players[m.actor.index()].hand.contains(&id)
        && !g.players.iter().any(|p| p.graveyard.contains(&id))
    {
        return 0.5;
    }
    let Some(o) = g.object(id) else { return 0.5 };
    let phase = if g.stack.iter().any(|s| s.controller != m.actor) {
        "reply"
    } else if g.turn.active_player != m.actor {
        "away"
    } else {
        match g.turn.phase {
            Phase::FirstMain => "early",
            Phase::NextMain => "late",
            _ => "combat",
        }
    };
    table
        .get(&format!("{phase}/{kind}/{}", o.name))
        .copied()
        .unwrap_or(0.5)
}

impl Student {
    pub(crate) fn load(replacement: Option<&'static Model>) -> Result<Self, String> {
        let timing = TIMING
            .get_or_init(|| {
                serde_json::from_str(include_str!("ace-timing.json")).map_err(|e| e.to_string())
            })
            .as_ref()
            .map_err(Clone::clone)?;
        Ok(Self {
            timing,
            evaluator: replacement.unwrap_or(Model::load()?),
        })
    }
    pub(super) fn evaluate(&self, g: &GameState, p: PlayerId, guide: f32) -> Option<f32> {
        self.blend(g, p, guide, 0.35)
    }
    pub(super) fn blend(&self, g: &GameState, p: PlayerId, guide: f32, weight: f32) -> Option<f32> {
        let sides = self.sides(g, p)?;
        let hand = g.players[p.index()]
            .hand
            .iter()
            .filter_map(|&id| g.object(id).map(|o| o.name.as_str()));
        let learned = self.evaluator.score(&sides, hand);
        Some((1. - weight) * guide + weight * learned)
    }

    fn sides(&self, g: &GameState, p: PlayerId) -> Option<[Side; 2]> {
        let mut sides = [p.index(), p.index() ^ 1].map(|i| {
            let s = &g.players[i];
            Side::new(s.life, s.hand.len(), s.id == g.turn.active_player)
        });
        for &id in &g.battlefield {
            if g.is_face_down(id) {
                return None;
            }
            let o = g.object(id)?;
            let side = usize::from(g.controller_of(o) != p);
            sides[side].add(
                self.evaluator,
                o.name.as_str(),
                o.is_land(),
                o.is_creature(),
                g.is_tapped(id),
                g.calculated_power(id).unwrap_or(0),
                g.calculated_toughness(id).unwrap_or(0),
            );
        }
        Some(sides)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn card_sample(&self, g: &GameState, p: PlayerId) -> Option<serde_json::Value> {
        let sides = self.sides(g, p)?;
        let mut terms = vec![1.];
        let mut field = [vec![], vec![]];
        for i in 0..2 {
            terms.extend(sides[i].terms(sides[1 - i].life));
        }
        for &id in &g.battlefield {
            field[usize::from(g.controller_of(g.object(id)?) != p)].push(g.object(id)?.name.as_str());
        }
        let hand = g.players[p.index()].hand.iter()
            .map(|&id| g.object(id).map(|o| o.name.as_str()))
            .collect::<Option<Vec<_>>>()?;
        let prior = self.evaluator.score(&sides, hand.iter().copied());
        Some(serde_json::json!({"terms":terms,"field":field,"hand":hand,"prior":prior}))
    }
}
