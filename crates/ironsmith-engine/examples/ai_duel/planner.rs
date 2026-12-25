//! Single-observer PUCT. All nodes are choices by the same observer. The
//! other seat plays from its own sampled hand, never from the original one.
use crate::{
    Agent, CardDefinition, GameState, Model, Rng, Seat,
    cards::Features,
    interaction::{Lists, mana_up},
    policy::Row,
    position::{self, Network, Position},
};
use ironsmith::{
    ExecutionProgress, TriggerQueue, TurnRunner, TurnRunnerState,
    decision::{AttackerDeclaration, GameResult, LegalAction},
    game_state::Phase,
    run_priority_loop_with,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    hash::{Hash, Hasher},
    rc::Rc,
};

// Search-coverage experiments; the defaults are the shipped behaviour.
pub(crate) fn knob(name: &str, default: usize) -> usize {
    use std::sync::OnceLock;
    static KNOBS: OnceLock<std::collections::HashMap<String, usize>> = OnceLock::new();
    KNOBS
        .get_or_init(|| {
            [
                "PLANNER_ROOTS",
                "PLANNER_WIDTH",
                "PLANNER_FORCE",
                "PLANNER_ATTACK",
                "PLANNER_MATCHED",
            ]
            .into_iter()
            .filter_map(|k| Some((k.to_string(), std::env::var(k).ok()?.parse().ok()?)))
            .collect()
        })
        .get(name)
        .copied()
        .unwrap_or(default)
}

#[derive(Default, Clone)]
pub struct Planner {
    pub collect: bool,
    pub alternate: bool,
    pub changed: bool,
    pub positions: Vec<Value>,
    pub comparison: Option<Box<crate::spell_worlds::Comparison>>,
    pub choices: Vec<Value>,
    pub budget: Option<usize>,
    /// Per-seat override of `budget`, for benchmarks between search levels.
    pub seat_budget: [Option<usize>; 2],
    pub forced: Option<(usize, LegalAction)>,
    defs: Rc<BTreeMap<String, CardDefinition>>,
    last: Option<u32>,
    searches: [usize; 2],
    trial: Option<Trial>,
    pub continuation: Option<Trial>,
}
impl Planner {
    pub fn load(&mut self, decks: [&[CardDefinition]; 2]) {
        let mut map = BTreeMap::new();
        for d in decks.into_iter().flatten() {
            map.entry(d.name().to_owned()).or_insert_with(|| d.clone());
        }
        self.defs = Rc::new(map);
    }
    // Each deployed player owns its search allowance. Keep the historical
    // five-root game limit for offline teacher trace generation.
    fn reserve_search(&mut self, seat: usize, budget: usize) -> bool {
        let full = if self.collect {
            self.searches.iter().sum::<usize>() >= 5
        } else {
            self.searches[seat] >= knob("PLANNER_ROOTS", 3)
        };
        if budget == 0 || full {
            return false;
        }
        self.searches[seat] += 1;
        true
    }

    /// Supervision only. At the end of our own turn we know which answers
    /// we retained. At inference only the public bucket is observable.
    pub fn retention(&mut self, g: &GameState, lists: &Lists) {
        let seat = g.turn.active_player.index();
        let mana = mana_up(g, seat);
        let hand = &g.players[seat].hand;
        if mana == 0 || hand.is_empty() {
            return;
        }
        let unseen = lists.unseen(g, seat);
        let possible = lists
            .profiles(seat)
            .filter(|(_, _, f)| affordable(f, mana))
            .map(|(name, _, _)| unseen[name])
            .sum::<usize>();
        let pool = unseen.values().sum::<usize>();
        if pool < hand.len() || possible == 0 || possible == pool {
            return;
        }
        let actual = hand
            .iter()
            .filter(|&&id| {
                g.object(id)
                    .is_some_and(|o| affordable(&crate::cards::features(o), mana))
            })
            .count();
        self.choices
            .push(json!({"retention":[bucket(g,seat),actual,hand.len(),possible,pool]}));
    }
    pub fn observe(&mut self, g: &GameState, lists: &Lists) {
        if self.collect
            && g.turn.turn_number <= 40
            && let Some(p) = Position::read(g, lists)
        {
            self.positions.push(json!([
                g.turn.turn_number,
                g.turn.active_player.index(),
                p.row()
            ]));
        }
    }
}
#[derive(Default, Clone)]
struct Edge {
    visits: u32,
    sum: f32,
    prior: f32,
}
impl Edge {
    fn q(&self) -> f32 {
        if self.visits == 0 {
            0.5
        } else {
            self.sum / self.visits as f32
        }
    }
}
fn edges(scores: &[f32]) -> Vec<Edge> {
    let max = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let exp: Vec<_> = scores
        .iter()
        .map(|s| (s - max).clamp(-3., 0.).exp())
        .collect();
    let sum = exp.iter().sum::<f32>();
    exp.iter()
        .map(|e| Edge {
            prior: e / sum,
            ..Default::default()
        })
        .collect()
}
fn select(node: &[Edge]) -> usize {
    if let Some(i) = node.iter().position(|e| e.visits == 0) {
        return i;
    }
    let scale = 0.45 * (node.iter().map(|e| e.visits).sum::<u32>() as f32).sqrt();
    let score = |e: &Edge| e.q() + scale * e.prior / (e.visits + 1) as f32;
    (0..node.len())
        .max_by(|&i, &j| score(&node[i]).total_cmp(&score(&node[j])))
        .unwrap()
}
type Tree = BTreeMap<u64, Vec<Edge>>;
#[derive(Clone, Default)]
pub struct Trial {
    replay: bool,
    actor: usize,
    path: Vec<(u64, usize)>,
    tree: Tree,
    limit: usize,
}
impl Trial {
    fn branch(&mut self, p: Position, menu: &impl std::fmt::Debug, scores: &[f32]) -> usize {
        // The tree key uses only the observer's cards and public history.
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.path.hash(&mut h);
        format!("{menu:?}").hash(&mut h);
        for f in p.global.iter().chain(p.tokens.iter().flatten()) {
            f.to_bits().hash(&mut h);
        }
        let key = h.finish() | 1;
        if self.replay {
            // Reuse only the exact observed continuation. A new response,
            // draw or changed menu invalidates the rest of the plan.
            let Some(node) = self
                .tree
                .get(&key)
                .filter(|n| n.len() == scores.len() && n.iter().all(|e| e.visits > 0))
            else {
                self.limit = 0;
                return 0;
            };
            let pick = best(node);
            self.path.push((key, pick));
            return pick;
        }
        let node = self.tree.entry(key).or_insert_with(|| edges(scores));
        if node.len() != scores.len() {
            return 0;
        }
        let pick = select(node);
        self.path.push((key, pick));
        pick
    }
    fn backup(&mut self, value: f32) {
        for &(id, pick) in &self.path {
            let e = &mut self.tree.get_mut(&id).unwrap()[pick];
            e.visits += 1;
            e.sum += value;
        }
    }
}
pub fn attack(
    a: &mut Agent<'_>,
    g: &GameState,
    c: &ironsmith::decisions::context::AttackersContext,
    base: Vec<AttackerDeclaration>,
) -> Vec<AttackerDeclaration> {
    let Some(trial) = a.planner.trial.as_mut().or(a.planner.continuation.as_mut()) else {
        return base;
    };
    if trial.actor != c.player.index()
        || trial.path.len() >= trial.limit
        || c.attacker_options.is_empty()
    {
        return base;
    }
    let Some(p) = Position::read(g, &a.lists) else {
        return base;
    };
    let mut plans = crate::plans::attacks(c, base);
    plans.truncate(4);
    let mut scores = vec![0.; plans.len()];
    scores[0] = 1.;
    let pick = trial.branch(p, &plans, &scores);
    plans.swap_remove(pick)
}

fn outcome(r: GameResult, seat: usize) -> Option<f32> {
    match r {
        GameResult::Winner(w) => Some((w.index() == seat) as u8 as f32),
        GameResult::Draw => Some(0.5),
        _ => None,
    }
}
fn simulate(g: GameState, bot: &mut Agent<'_>, net: &Network) -> Option<f32> {
    let actor = g.turn.active_player.index();
    let turn = g.turn.turn_number;
    let mut state = crate::duel::Duel::new(g);
    // The window has already begun. Re-entering FirstMain would trigger
    // Saga counters and other beginning-of-main effects twice.
    state.runner = TurnRunner::from_state_for_sync(TurnRunnerState::FirstMainPriority);
    let mut queue = TriggerQueue::new();
    let result = run_priority_loop_with(&mut state.game, &mut queue, bot).ok()?;
    if bot.planner.forced.is_some() || bot.ready().is_err() {
        return None;
    }
    match result {
        ExecutionProgress::GameOver(r) => return outcome(r, actor),
        ExecutionProgress::Pending(_) => return None,
        ExecutionProgress::Complete(()) => {}
    }
    for _ in 0..128 {
        let t = state.game.turn.turn_number;
        let stop = if net.version < 21 {
            matches!(state.runner.state(), TurnRunnerState::NextMain)
        } else {
            t >= turn.saturating_add(if net.version >= 22 { 2 } else { 1 })
                && matches!(state.runner.state(), TurnRunnerState::FirstMain)
        };
        if stop {
            let p = Position::read(&state.game, &bot.lists)?;
            let v = 1. / (1. + (-net.logit(&p)).exp());
            return Some(if state.game.turn.active_player.index() == actor {
                v
            } else {
                1. - v
            });
        }
        if let Some(result) = state.step(bot, true).ok()? {
            return outcome(result, actor);
        }
    }
    None
}

fn affordable(f: &Features, mana: usize) -> bool {
    f.contains_key("type.instant") && f.get("mana_value").copied().unwrap_or(0.) <= mana as f32
}
fn bucket(g: &GameState, seat: usize) -> usize {
    mana_up(g, seat).saturating_sub(1).min(2) + 3 * usize::from(g.players[seat].hand.len() >= 4)
}
// The worker can be in deferred display mode. Use the same bounded
// payment analysis as the native arena for hypothetical moves only.
pub(crate) struct AnalysisSettings {
    deferred: bool,
    bounded: bool,
    proof_budget: usize,
    proven_only: u64,
}
impl AnalysisSettings {
    pub(crate) fn enter() -> Self {
        use ironsmith::game_loop::*;
        let saved = Self {
            deferred: priority_analysis_deferred(),
            bounded: priority_analysis_bounded(),
            proof_budget: priority_analysis_bounded_proof_budget(),
            proven_only: priority_analysis_proven_offers_only(),
        };
        // Deferred presentation initially supplies only Pass. A simulation
        // has no UI worker to fill in the rest of that menu.
        set_priority_analysis_deferred(false);
        set_priority_analysis_bounded(true);
        set_priority_analysis_bounded_proof_budget(0);
        set_priority_analysis_proven_offers_only(0);
        saved
    }
}
impl Drop for AnalysisSettings {
    fn drop(&mut self) {
        use ironsmith::game_loop::*;
        set_priority_analysis_deferred(self.deferred);
        set_priority_analysis_bounded(self.bounded);
        set_priority_analysis_bounded_proof_budget(self.proof_budget);
        set_priority_analysis_proven_offers_only(self.proven_only);
    }
}
fn search(
    a: &mut Agent<'_>,
    g: &GameState,
    model: &Model,
    net: &Network,
    menu: &[&LegalAction],
    scores: &[f32],
    budget: usize,
) -> Option<Vec<Edge>> {
    let actor = g.turn.active_player.index();
    #[cfg(target_arch = "wasm32")]
    let _settings = AnalysisSettings::enter();
    let defs = a
        .planner
        .defs
        .iter()
        .map(|(k, v)| (k.as_str(), v))
        .collect();
    let weight = if net.version >= 22 {
        net.retention[bucket(g, 1 - actor)]
    } else {
        1.
    };
    let mut tree = Tree::from([(0, edges(scores))]);
    let mut world = None;
    let width = menu.len();
    // During dataset collection compare every root on identical hidden
    // worlds. Discard the menu if even one continuation fails.
    let repeats = if a.planner.collect {
        knob("PLANNER_MATCHED", 0).min(8)
    } else {
        0
    };
    let budget = if repeats == 0 {
        budget
    } else {
        repeats * width
    };
    for i in 0..budget {
        if i % width == 0 {
            let salt =
                0xbc71e0ad94 ^ (actor as u64) << 40 ^ (g.turn.turn_number as u64) << 16 ^ i as u64;
            let mut s =
                crate::coach::sample_with_belief(g, &a.lists, &defs, actor, Rng(salt), weight)
                    .ok()?;
            s.set_random_seed(salt);
            world = Some(s);
        }
        let pick = if repeats > 0 || i < width {
            i % width
        } else {
            select(&tree[&0])
        };
        let mut bot = Agent::predictor(model, &a.lists);
        bot.spells = true;
        bot.used_sources = a.used_sources.clone();
        bot.signals = a.signals;
        bot.planner.forced = Some((actor, menu[pick].clone()));
        bot.planner.trial = Some(Trial {
            replay: false,
            actor,
            path: vec![(0, pick)],
            tree,
            limit: match net.version {
                19 => 1,
                20 => 2,
                _ => 5,
            },
        });
        let value = simulate(world.as_ref()?.clone(), &mut bot, net);
        let mut trial = bot.planner.trial.take()?;
        if let Some(v) = value {
            trial.backup(v);
        } else if repeats > 0 {
            return None;
        }
        tree = trial.tree;
    }
    let root = tree.remove(&0)?;
    if net.version >= 21 && root.iter().all(|e| e.visits > 0) {
        a.planner.continuation = Some(Trial {
            actor,
            replay: true,
            path: vec![(0, best(&root))],
            tree,
            limit: 5,
        });
    }
    Some(root)
}

/// Experiment: when passing into combat is the only priority action, still
/// run the lookahead so its rollouts compare attack plans. The best line is
/// kept as the continuation that planner::attack follows in the real combat.
pub fn pass_root(a: &mut Agent<'_>, g: &GameState, seat: usize, pass: &LegalAction) {
    let t = g.turn.turn_number;
    *a.events[seat].entry("pass_root_called").or_default() += 1;
    if g.turn.phase == Phase::FirstMain {
        *a.events[seat].entry("pass_root_main").or_default() += 1;
    }
    if knob("PLANNER_ATTACK", 0) == 0
        || seat != g.turn.active_player.index()
        || g.turn.phase != Phase::FirstMain
        || !g.stack.is_empty()
        || t < 2
    {
        return;
    }
    *a.events[seat].entry("pass_root_seen").or_default() += 1;
    if a.planner.last == Some(t) || a.planner.trial.is_some() {
        *a.events[seat].entry("pass_root_busy").or_default() += 1;
        return;
    }
    let Seat::Network(model) = a.seats[seat] else {
        return;
    };
    let Some(net) = model.planner.as_ref() else {
        return;
    };
    let budget = a.planner.seat_budget[seat]
        .or(a.planner.budget)
        .unwrap_or(net.simulations);
    if !a.planner.reserve_search(seat, budget) {
        return;
    }
    a.planner.last = Some(t);
    *a.events[seat].entry("attack_roots").or_default() += 1;
    if search(a, g, model, net, &[pass], &[0.], budget).is_none() {
        *a.events[seat].entry("planner_skips").or_default() += 1;
    }
}

pub fn choose(
    a: &mut Agent<'_>,
    g: &GameState,
    seat: usize,
    base: usize,
    actions: &[&LegalAction],
    options: &[(Row, i32)],
    profiles: &[Features],
) -> usize {
    let t = g.turn.turn_number;
    // Experiment: also search when the policy passes into combat, so the
    // rollouts compare attack plans (planner::attack branches them).
    let attack_root = knob("PLANNER_ATTACK", 0) != 0
        && g.turn.phase == Phase::FirstMain
        && matches!(actions[base], LegalAction::PassPriority);
    if seat != g.turn.active_player.index()
        || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
        || !g.stack.is_empty()
        || t < if attack_root { 2 } else { 3 }
        || !(attack_root || matches!(actions[base], LegalAction::CastSpell { .. }))
        || (options[base].0[20] > 0. && options[base].0[19] > 0.)
    {
        return base;
    }
    let Seat::Network(model) = a.seats[seat] else {
        return base;
    };
    let Some(head) = model.cards.as_ref() else {
        return base;
    };
    if profiles.len() != actions.len() {
        return base;
    }
    let mut ids = vec![base];
    let prior = |i: usize| head.score(&options[i].0, &profiles[i]);
    let mut others: Vec<_> = (0..actions.len())
        .filter(|&i| i != base && matches!(actions[i], LegalAction::CastSpell { .. }))
        .collect();
    others.sort_by(|&i, &j| prior(j).total_cmp(&prior(i)));
    ids.extend(others.into_iter().take(knob("PLANNER_WIDTH", 2)));
    if let Some(pass) = actions
        .iter()
        .position(|a| matches!(a, LegalAction::PassPriority))
        && pass != base
    {
        ids.push(pass);
    }
    if ids.len() < 2 && !attack_root {
        return base;
    }
    if let Some(trial) = a.planner.trial.as_mut().or(a.planner.continuation.as_mut()) {
        if trial.actor != seat || trial.path.len() >= trial.limit {
            return base;
        }
        let Some(p) = Position::read(g, &a.lists) else {
            return base;
        };
        let scores: Vec<_> = ids.iter().map(|&i| prior(i)).collect();
        let menu: Vec<_> = ids.iter().map(|&i| &profiles[i]).collect();
        return ids[trial.branch(p, &menu, &scores)];
    }
    use position::Allocation;
    let allocation = if a.planner.collect {
        Allocation::Standard
    } else {
        model
            .planner
            .as_ref()
            .map_or(Allocation::Standard, Network::allocation)
    };
    let selective = allocation != Allocation::Standard;
    let later = g.turn.phase != Phase::FirstMain || a.planner.last == Some(t);
    let matched = a.planner.collect && knob("PLANNER_MATCHED", 0) > 0;
    if matched && g.turn.phase != Phase::FirstMain {
        return base;
    }
    if (later || matched)
        && ((!selective && !matched)
            || !ids
                .get(1)
                .is_some_and(|&i| matches!(actions[i], LegalAction::CastSpell { .. })))
    {
        return base;
    }
    if !later {
        a.planner.last = Some(t);
    }
    if a.planner.alternate && !a.planner.changed {
        a.planner.changed = true;
        a.planner.choices.push(json!({"fork":t,"seat":seat}));
        return ids[1];
    }
    let Some(net) = model.planner.as_ref() else {
        return base;
    };
    let Some(view) = Position::read(g, &a.lists) else {
        return base;
    };
    let rows: Vec<_> = ids
        .iter()
        .map(|&i| {
            let mut row = options[i].0.to_vec();
            row.extend(position::encode(&profiles[i]));
            row.extend_from_slice(&view.global);
            for list in view.tokens.iter().rev().take(2) {
                row.extend_from_slice(&list[16..26]);
            }
            row
        })
        .collect();
    let mut student: Vec<_> = rows.iter().map(|r| net.prior(r)).collect();
    let joint = net.guidance(&view, &rows);
    if let Some(heads) = joint.as_ref().filter(|_| !attack_root) {
        *a.events[seat].entry("joint_roots").or_default() += 1;
        if matches!(
            allocation,
            Allocation::Compare | Allocation::Filter | Allocation::Aim | Allocation::Variable
        ) {
            let spells = ids
                .iter()
                .take_while(|&&i| matches!(actions[i], LegalAction::CastSpell { .. }))
                .count();
            if net.simulations == 0 && a.planner.seat_budget[seat].unwrap_or(0) == 0 {
                // Keep the original distilled first-main decision as the
                // fallback. Later actions cannot introduce a new pass.
                let incumbent = if later {
                    0
                } else {
                    (0..student.len())
                        .max_by(|&i, &j| student[i].total_cmp(&student[j]))
                        .filter(|&i| student[i] > student[0] + 0.15)
                        .unwrap_or(0)
                };
                let pick = agreement(heads, spells, incumbent);
                let event = if pick != incumbent {
                    "joint_agreed_change"
                } else {
                    "joint_retained"
                };
                *a.events[seat].entry(event).or_default() += 1;
                return ids[pick];
            }
            // A binary spell/pass decision keeps the existing fast policy.
            // The new supervision is about the relative order of actual spells.
            if spells == 1 {
                *a.events[seat].entry("joint_single").or_default() += 1;
                return if student[1] > student[0] + 0.15 {
                    ids[1]
                } else {
                    base
                };
            }
            let (pick, gap) = compare_spells(heads, spells);
            // Resolve an unambiguous preference directly. Spend simulations
            // only on competing spells with close scores at a search root.
            if (later || gap >= 0.15) && knob("PLANNER_FORCE", 0) == 0 {
                *a.events[seat].entry("joint_direct").or_default() += 1;
                if pick != 0 {
                    *a.events[seat].entry("joint_sequence").or_default() += 1;
                }
                return ids[pick];
            }
        }
        for (i, prior) in student.iter_mut().enumerate() {
            // A relative Q advantage of eight points equals one logit.
            let advantage = ((heads.q[i] - heads.q[0]) / 0.08).clamp(-2., 2.);
            *prior += heads.blend * (heads.policy[i] + advantage - *prior);
        }
    }
    if allocation == Allocation::Selective
        && let Some(heads) = &joint
    {
        let spells = ids
            .iter()
            .take_while(|&&i| matches!(actions[i], LegalAction::CastSpell { .. }))
            .count();
        if later {
            // Later casts can use the fast heads, never start a search
            // from an incompatible phase or override a continued plan.
            let pick = sibling(heads, spells);
            if pick != 0 {
                *a.events[seat].entry("joint_sequence").or_default() += 1;
            }
            return ids[pick];
        }
        if spells == 1 && heads.policy[0] >= heads.policy[1] && heads.q[0] >= heads.q[1] {
            *a.events[seat].entry("joint_saved").or_default() += 1;
            return base;
        }
    }
    let budget = a.planner.seat_budget[seat]
        .or(a.planner.budget)
        .unwrap_or(net.simulations);
    let fast = || {
        (0..ids.len())
            .max_by(|&i, &j| student[i].total_cmp(&student[j]))
            .filter(|&i| student[i] > student[0] + 0.15)
            .unwrap_or(0)
    };
    if !a.planner.reserve_search(seat, budget) {
        let pick = fast();
        if pick != 0 {
            *a.events[seat].entry("distilled_changes").or_default() += 1;
        }
        return ids[pick];
    }

    if net.version == 19 {
        ids.truncate(2);
    }
    let menu: Vec<_> = ids.iter().map(|&i| actions[i]).collect();
    let scores: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(k, &i)| (prior(i) - prior(base)).clamp(-2., 0.) + student[k])
        .collect();
    let result = search(a, g, model, net, &menu, &scores, budget.max(menu.len()));
    let Some(edges) = result.filter(|r| r.iter().all(|e| e.visits > 0)) else {
        *a.events[seat].entry("planner_skips").or_default() += 1;
        return base;
    };
    let mut pick = best(&edges);
    if let Some(heads) = &joint {
        // Smooth noisy low-visit estimates with a fractional observation.
        // Keep raw visits and values intact for future teacher datasets.
        let smoothed: Vec<_> = edges
            .iter()
            .zip(&heads.q)
            .map(|(edge, q)| {
                let weight = heads.blend / (heads.blend + edge.visits as f32);
                Edge {
                    sum: edge.q() * (1. - weight) + q * weight,
                    visits: 1,
                    prior: edge.prior,
                }
            })
            .collect();
        let alt = best(&smoothed);
        if alt != pick {
            *a.events[seat].entry("joint_q_changes").or_default() += 1;
        }
        pick = alt;
        // Continuation keys include the chosen root. Smoothing may have
        // changed that choice after search built the initial replay path.
        if let Some(plan) = a.planner.continuation.as_mut() {
            plan.path[0].1 = pick;
        }
    }
    if a.planner.collect {
        let visits: Vec<_> = edges.iter().map(|e| e.visits).collect();
        let values: Vec<_> = edges.iter().map(Edge::q).collect();
        a.planner.choices.push(json!({"seat":seat,"turn":t,"view":view.row(),"rows":&rows[..edges.len()],"visits":visits,"values":values,"pick":pick}));
    }
    *a.events[seat].entry("planner_roots").or_default() += 1;
    if pick != 0 {
        *a.events[seat].entry("search_changes").or_default() += 1;
    }
    ids[pick]
}

// Keep a deliberate hold. Competing casts can displace the student
// only if both heads favor the same cast over every rival.
fn agreement(heads: &position::Guidance, spells: usize, incumbent: usize) -> usize {
    if spells < 2 || incumbent >= spells {
        return incumbent;
    }
    (0..spells)
        .find(|&i| {
            (0..spells).all(|j| {
                i == j
                    || (heads.policy[i] > heads.policy[j] + 0.10 && heads.q[i] > heads.q[j] + 0.01)
            })
        })
        .unwrap_or(incumbent)
}

fn compare_spells(heads: &position::Guidance, spells: usize) -> (usize, f32) {
    let score = |i: usize| heads.policy[i] + heads.q[i] / 0.08;
    let mut pick = 0;
    let mut second = f32::NEG_INFINITY;
    for i in 1..spells {
        if score(i) > score(pick) {
            second = score(pick);
            pick = i
        } else {
            second = second.max(score(i))
        }
    }
    (pick, score(pick) - second)
}

fn sibling(heads: &position::Guidance, spells: usize) -> usize {
    // Require agreement from both heads. Ignore the pass option.
    let score = |i: usize| heads.policy[i] + heads.q[i] / 0.08;
    (1..spells)
        .filter(|&i| {
            heads.q[i] > heads.q[0]
                && heads.policy[i] > heads.policy[0]
                && score(i) > score(0) + 0.15
        })
        .max_by(|&i, &j| score(i).total_cmp(&score(j)))
        .unwrap_or(0)
}

fn best(edges: &[Edge]) -> usize {
    let mut pick = 0;
    for i in 1..edges.len() {
        if edges[i].q() > edges[pick].q() + if pick == 0 { 0.012 } else { 0. } {
            pick = i;
        }
    }
    pick
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agreement_requires_a_clear_winner_from_both_heads_and_respects_a_hold() {
        let mut h = position::Guidance {
            policy: vec![0., 0.8, 0.4, 2.],
            q: vec![0.4, 0.55, 0.5, 0.9],
            blend: 0.45,
        };
        assert_eq!(agreement(&h, 3, 0), 1);
        assert_eq!(agreement(&h, 3, 3), 3);
        assert_eq!(agreement(&h, 1, 0), 0);
        h.q[2] = 0.65;
        assert_eq!(agreement(&h, 3, 0), 0);
        assert_eq!(agreement(&h, 3, 2), 2);
        h.q[2] = 0.546;
        assert_eq!(agreement(&h, 3, 0), 0);
        h.q[2] = 0.4;
        h.policy[2] = 0.78;
        assert_eq!(agreement(&h, 3, 0), 0);
    }
    #[test]
    fn direct_ranking_ignores_pass_and_measures_the_runner_up() {
        let mut h = position::Guidance {
            policy: vec![0., 0.2, 0.4, 3.0],
            q: vec![0.5, 0.5, 0.5, 1.],
            blend: 0.5,
        };
        let (pick, gap) = compare_spells(&h, 3);
        assert_eq!(pick, 2);
        assert!((gap - 0.2).abs() < 1e-5);
        h.q[0] = 0.8;
        assert_eq!(compare_spells(&h, 3).0, 0);
        h.q[0] = 0.5;
        h.policy[1] = 0.;
        assert_eq!(compare_spells(&h, 2), (0, 0.));
    }
    #[test]
    fn later_spells_need_agreement_and_cannot_become_a_pass() {
        let mut h = position::Guidance {
            policy: vec![0., 0.2, 1.0],
            q: vec![0.5, 0.55, 0.9],
            blend: 0.5,
        };
        assert_eq!(sibling(&h, 2), 1);
        h.q[1] = 0.45;
        assert_eq!(sibling(&h, 2), 0);
        h.q[1] = 0.6;
        h.policy[1] = -0.1;
        assert_eq!(sibling(&h, 2), 0);
    }
    #[test]
    fn search_rivals_never_spend_each_others_budget() {
        let mut p = Planner::default();
        assert!(!p.reserve_search(1, 0));
        for seat in [0, 1] {
            for _ in 0..3 {
                assert!(p.reserve_search(seat, 4))
            }
            assert!(!p.reserve_search(seat, 4));
        }
        let mut teacher = Planner {
            collect: true,
            ..Default::default()
        };
        for s in [0, 0, 0, 0, 1] {
            assert!(teacher.reserve_search(s, 10))
        }
        assert!(!teacher.reserve_search(1, 10));
    }

    #[test]
    fn puct_explores_then_uses_both_prior_and_value() {
        let mut node = edges(&[0., -1.]);
        assert_eq!(select(&node), 0);
        node[0].visits = 1;
        assert_eq!(select(&node), 1);
        node[1].visits = 1;
        assert_eq!(select(&node), 0);
        node[1].sum = 1.;
        assert_eq!(select(&node), 1);
    }
    #[test]
    fn continuations_require_the_same_observation_and_action_history() {
        let mut trial = Trial {
            limit: 5,
            ..Default::default()
        };
        let pos = |life: f32| Position {
            global: vec![life],
            tokens: vec![],
        };
        for value in [0.2, 0.9] {
            trial.path.clear();
            trial.branch(pos(1.), &"a", &[0., 0.]);
            trial.backup(value);
        }
        trial.replay = true;
        trial.path.clear();
        assert_eq!(trial.branch(pos(1.), &"a", &[0., 0.]), 1);
        assert_eq!(trial.branch(pos(1.), &"a", &[0., 0.]), 0);
        assert_eq!(trial.limit, 0);
        trial.path.clear();
        assert_eq!(trial.branch(pos(0.), &"a", &[0., 0.]), 0);
    }
}

#[cfg(test)]
mod integration {
    use super::*;
    #[test]
    fn packaged_weights_replay_full_duels_and_generate_search_targets() {
        let mut data: Value =
            serde_json::from_slice(include_bytes!("../../../ironsmith-duel-ai/duel-v18.json"))
                .unwrap();
        let classic = Model::parse(&data).unwrap();
        data["planner"] = serde_json::from_slice(include_bytes!(
            "../../../ironsmith-duel-ai/duel-v24-planner.json"
        ))
        .unwrap();
        let model = Model::parse(&data).unwrap();
        assert_eq!(model.planner.as_ref().unwrap().version, 24);
        let decks = [crate::deck(true), crate::deck(false)];
        for budget in [0, 4] {
            let mut a = Agent::new([Seat::Network(&model), Seat::Network(&classic)], 0, false);
            a.spells = true;
            a.planner.collect = true;
            a.planner.budget = Some(budget);
            a.planner.load([&decks[0], &decks[1]]);
            crate::duel::play(crate::deal_format(42, &decks, "modern"), &mut a).unwrap();
            let decisions: Vec<_> = a
                .planner
                .choices
                .iter()
                .filter(|r| r.get("visits").is_some())
                .collect();
            assert_eq!(decisions.is_empty(), budget == 0);
            for row in decisions {
                assert_eq!(row["seat"], 0);
                assert!(
                    row["visits"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|v| v.as_u64().unwrap() > 0)
                );
            }
        }
        data["planner"]["student_check"][1] = json!(1000000);
        assert!(Model::parse(&data).is_err());
    }
}
