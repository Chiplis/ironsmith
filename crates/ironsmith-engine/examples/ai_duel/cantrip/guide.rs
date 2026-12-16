//! Local implementation of the guide-long policy in jepa_turn.py.
//! A checkpoint belongs to a single priority or combat window. Hypothetical
//! branches get their own decision hooks and cannot recurse into the guide.
use crate::{
    Agent, CardDefinition, CardType, GameState, PlayerId, Rng, TriggerQueue, coach,
    duel::Duel,
    guide_value::Value,
    port::{Item, Port},
};
use ironsmith::{
    ObjectId, PriorityLoopState, TurnRunner,
    decision::GameResult,
    decisions::context::{AttackersContext, BlockersContext, DecisionContext},
    game_state::Step,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

const BUDGET: u32 = 144;
const MARGIN: f32 = 0.032;
const MAX_STEPS: usize = 160;

pub(super) struct Guide {
    policy: Rc<Policy>,
    stats: Rc<RefCell<Stats>>,
}

struct Policy {
    defs: BTreeMap<String, CardDefinition>,
    value: &'static Value,
}

#[derive(Default)]
struct Stats {
    probes: u32,
    scores: u32,
    changes: u32,
    seen: BTreeSet<u64>,
}

enum Window {
    Priority(Box<PriorityLoopState>),
    Attack(AttackersContext),
    Block(BlockersContext),
}

struct Root {
    duel: Duel,
    agent: Agent<'static>,
    actor: PlayerId,
    window: Window,
    policy: Rc<Policy>,
    prefix: Vec<Pick>,
    pending: Option<Pick>,
}

// A simulated follow-up is eligible only if both trials and the real game
// agree on the prompt, public position, own hand and incumbent answer.
#[derive(Clone, PartialEq, Eq)]
struct Menu {
    actor: PlayerId,
    source: Option<ObjectId>,
    items: Vec<Item>,
    base: usize,
    view: u64,
}
type Pick = (Menu, usize);

fn fingerprint(g: &GameState, p: PlayerId) -> u64 {
    let mut h = DefaultHasher::new();
    g.turn.turn_number.hash(&mut h);
    g.turn.active_player.hash(&mut h);
    g.turn.step.hash(&mut h);
    p.hash(&mut h);
    for seat in &g.players {
        (
            seat.life,
            seat.hand.len(),
            seat.library.len(),
            seat.poison_counters,
            seat.energy_counters,
        )
            .hash(&mut h);
        for &id in &seat.graveyard {
            if let Some(o) = g.object(id) {
                o.name.hash(&mut h);
            }
        }
    }
    for &id in &g.players[p.index()].hand {
        if let Some(o) = g.object(id) {
            o.name.hash(&mut h);
        }
    }
    for &id in &g.battlefield {
        if !g.is_face_down(id)
            && let Some(o) = g.object(id)
        {
            (
                o.name.as_str(),
                g.controller_of(o),
                g.is_tapped(id),
                g.damage_on(id),
                g.calculated_power(id),
                g.calculated_toughness(id),
            )
                .hash(&mut h);
        }
    }
    for s in &g.stack {
        s.controller.hash(&mut h);
        if let Some(o) = g.object(s.object_id) {
            o.name.hash(&mut h);
        }
    }
    h.finish()
}

impl Guide {
    pub(super) fn new(decks: [&[CardDefinition]; 2]) -> Result<Self, String> {
        let mut defs = BTreeMap::new();
        for d in decks.into_iter().flatten() {
            defs.entry(d.name().to_owned()).or_insert_with(|| d.clone());
        }
        Ok(Self {
            policy: Rc::new(Policy {
                defs,
                value: Value::get()?,
            }),
            stats: Default::default(),
        })
    }
    pub(super) fn counts(&self) -> [u32; 3] {
        let s = self.stats.borrow();
        [s.probes, s.scores, s.changes]
    }

    pub(super) fn prepare(
        &self,
        a: &mut Agent<'static>,
        g: &GameState,
        runner: Option<&TurnRunner>,
        queue: &TriggerQueue,
        priority: &PriorityLoopState,
        ctx: &DecisionContext,
    ) {
        // Payment, targeting and other continuations reuse the checkpoint
        // immediately before the action. Never fork an intermediate resolution.
        let window = match ctx {
            DecisionContext::Priority(c) => {
                a.port = None;
                if c.payment_proven_actions
                    .as_deref()
                    .unwrap_or(&c.actions)
                    .len()
                    < 2
                    || priority.has_pending_action()
                {
                    return;
                }
                Window::Priority(Box::new(priority.clone()))
            }
            DecisionContext::Attackers(c) => Window::Attack(c.clone()),
            DecisionContext::Blockers(c) => Window::Block(c.clone()),
            _ => return,
        };
        a.port = None;
        let Some(runner) = runner else { return };
        if self.stats.borrow().probes >= BUDGET || g.turn.turn_number == 0 {
            return;
        }
        let mut duel = Duel::new(g.clone());
        duel.runner = runner.clone();
        duel.queue = queue.clone();
        let root = RefCell::new(Root {
            duel,
            agent: a.clone(),
            actor: ctx.player(),
            window,
            policy: self.policy.clone(),
            prefix: vec![],
            pending: None,
        });
        let stats = self.stats.clone();
        a.port = Some(Box::new(Port {
            hook: Rc::new(move |g, _, actor, source, items, base, _| {
                let mut root = root.borrow_mut();
                if actor != root.actor
                    || root.duel.game.turn.turn_number != g.turn.turn_number
                    || root.prefix.len() >= 40
                {
                    return base;
                }
                let menu = Menu {
                    actor,
                    source,
                    items: items.to_vec(),
                    base,
                    view: fingerprint(g, actor),
                };
                let pick = root.decide(g, &menu, &mut stats.borrow_mut());
                root.prefix.push((menu, pick));
                pick
            }),
            full: true,
            independent_combat: true,
            expanded: [true; 2],
            safe: vec![],
            end: None,
            suspended: Rc::new(|| false),
        }));
    }
}

fn land(v: Item) -> bool {
    matches!(v, Item::Land(_) | Item::LandBack(_))
}
fn cast(v: Item) -> bool {
    matches!(v, Item::Cast(_) | Item::CastVia(..))
}
fn combat(v: Item) -> bool {
    matches!(v, Item::Attack(..) | Item::Block(..))
}
fn continuation(v: Item) -> bool {
    matches!(v, Item::Yes(_) | Item::Mode(_) | Item::Target(_)) || combat(v)
}

fn alternatives(g: &GameState, m: &Menu) -> Vec<usize> {
    let first = m.items[m.base];
    let hostile = g.battlefield.iter().any(|&id| {
        !g.is_face_down(id)
            && g.object(id).is_some_and(|o| {
                g.controller_of(o) != m.actor && o.card_types.contains(&CardType::Creature)
            })
    });
    if matches!(first, Item::Attack(_, true)) && !hostile {
        return vec![];
    }
    if !land(first) && !cast(first) && first != Item::Pass {
        if !m
            .items
            .iter()
            .any(|&i| continuation(i) || matches!(i, Item::Card(_)))
        {
            return vec![];
        }
        return (0..m.items.len())
            .filter(|&i| i != m.base)
            .take(6)
            .collect();
    }
    let step = g.turn.step;
    let active = g.turn.active_player == m.actor;
    let enemy = g.stack.iter().any(|s| s.controller != m.actor);
    let open = g.stack.is_empty();
    let main = step.is_none();
    let response = matches!(
        step,
        Some(Step::DeclareAttackers | Step::DeclareBlockers | Step::End)
    );
    let hold = enemy
        || response
        || matches!(
            step,
            Some(Step::Upkeep | Step::Draw | Step::BeginCombat | Step::EndCombat)
        );
    let key = |v| match v {
        Item::Cast(id)
        | Item::Land(id)
        | Item::LandBack(id)
        | Item::CastVia(id, _)
        | Item::Activate(id, _) => g.object(id).map(|o| {
            (
                o.name.to_string(),
                match v {
                    Item::CastVia(_, a) => 1 + a as usize,
                    Item::LandBack(_) => 257,
                    Item::Activate(_, i) => 258 + i,
                    _ => 0,
                },
            )
        }),
        _ => None,
    };
    let mut seen = BTreeSet::from([key(first)]);
    let mut out = vec![];
    for (i, &v) in m.items.iter().enumerate() {
        let ok = if land(first) {
            land(v) && g.turn.turn_number <= 7
        } else if cast(first) {
            cast(v) || (hold && v == Item::Pass)
        } else if cast(v) {
            enemy || (open && (response || (active && main && hostile)))
        } else {
            matches!(v, Item::Activate(..))
                && open
                && ((active && main)
                    || step == Some(Step::DeclareBlockers)
                    || (!active && step == Some(Step::End)))
        };
        if i != m.base && ok && seen.insert(key(v)) {
            out.push(i);
            if out.len() == 4 {
                break;
            }
        }
    }
    out
}

struct Line {
    choice: usize,
    next: Option<Pick>,
    value: f32,
}

impl Root {
    fn decide(&mut self, g: &GameState, m: &Menu, stats: &mut Stats) -> usize {
        if let Some((menu, pick)) = self.pending.take()
            && menu == *m
        {
            stats.changes += 1;
            return pick;
        }
        if stats.probes >= BUDGET {
            return m.base;
        }
        let mut choices = alternatives(g, m);
        if choices.is_empty() {
            return m.base;
        }
        let first = m.items[m.base];
        let mut h = DefaultHasher::new();
        g.turn.turn_number.hash(&mut h);
        if first == Item::Pass {
            g.turn.step.hash(&mut h);
        }
        format!("{:?}", m.items).hash(&mut h);
        if !stats.seen.insert(h.finish()) {
            return m.base;
        }
        stats.probes += 1;
        choices.insert(0, m.base);
        let horizon = if land(first) && g.turn.turn_number <= 6 {
            2
        } else if land(first)
            || cast(first)
            || combat(first)
            || (matches!(first, Item::Target(_)) && g.turn.turn_number >= 6)
        {
            1
        } else {
            0
        };
        let extend = combat(first) || cast(first) || first == Item::Pass;
        let mut rng = Rng(m.view ^ 0x9513_19c0_1543_912d);
        let mut previous: Option<Vec<Line>> = None;
        let defs = self
            .policy
            .defs
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        let evidence = coach::Evidence::at(&self.duel.game, &self.agent.lists, self.actor.index());
        let _settings = crate::planner::AnalysisSettings::enter();
        for _ in 0..4 {
            let salt = rng.next();
            let mut sample = match coach::sample_visible(
                &self.duel.game,
                &self.agent.lists,
                &defs,
                self.actor.index(),
                Rng(salt),
                1.,
                None,
                true,
                Some(&evidence),
            ) {
                Ok(g) => g,
                Err(_) => continue,
            };
            sample.set_random_seed(salt ^ 0x9513_19c0_1543_912d);
            let mut lines = Vec::new();
            for &choice in &choices {
                let mut path = self.prefix.clone();
                path.push((m.clone(), choice));
                let Some((value, next)) = self.rollout(&sample, &path, horizon) else {
                    break;
                };
                stats.scores += 1;
                lines.push(Line {
                    choice,
                    next: None,
                    value,
                });
                if extend
                    && let Some(menu) = next
                    && continuation(menu.items[menu.base])
                {
                    for i in (0..menu.items.len()).filter(|&i| i != menu.base).take(3) {
                        let pick = (menu.clone(), i);
                        path.push(pick.clone());
                        if let Some((value, _)) = self.rollout(&sample, &path, horizon) {
                            stats.scores += 1;
                            lines.push(Line {
                                choice,
                                next: Some(pick),
                                value,
                            });
                        }
                        path.pop();
                    }
                }
            }
            if lines.iter().filter(|l| l.next.is_none()).count() != choices.len() {
                continue;
            }
            if let Some(first) = &previous {
                if let Some(best) = select(first, &lines) {
                    stats.changes += u32::from(best.choice != m.base);
                    self.pending = best.next.clone();
                    return best.choice;
                }
                break;
            }
            if lines.iter().all(|l| l.value - lines[0].value < MARGIN / 2.) {
                break;
            }
            previous = Some(lines);
        }
        m.base
    }

    fn rollout(&self, g: &GameState, path: &[Pick], horizon: u32) -> Option<(f32, Option<Menu>)> {
        let mut d = Duel::new(g.clone());
        d.runner = self.duel.runner.clone();
        d.queue = self.duel.queue.clone();
        let mut a = self.agent.clone();
        let trace = Rc::new(RefCell::new(Replay {
            path: path.to_vec(),
            ..Default::default()
        }));
        let script = trace.clone();
        let stop = trace.clone();
        let actor = self.actor;
        let turn = g.turn.turn_number;
        a.port = Some(Box::new(Port {
            expanded: [true; 2],
            full: true,
            independent_combat: true,
            safe: vec![],
            end: None,
            suspended: Rc::new(move || stop.borrow().failed),
            hook: Rc::new(move |g, _, p, source, items, base, _| {
                let mut t = script.borrow_mut();
                t.work += 1;
                if t.work > MAX_STEPS {
                    t.failed = true;
                    return base;
                }
                if t.index >= t.path.len() && t.inspected {
                    return base;
                }
                let menu = Menu {
                    actor: p,
                    source,
                    items: items.to_vec(),
                    base,
                    view: fingerprint(g, p),
                };
                if let Some((expected, pick)) = t.path.get(t.index).cloned() {
                    if expected != menu {
                        t.failed = true;
                        return base;
                    }
                    t.index += 1;
                    return pick;
                }
                t.inspected = true;
                if p == actor && g.turn.turn_number == turn {
                    t.next = Some(menu);
                }
                base
            }),
        }));
        let mut cursor = None;
        match &self.window {
            Window::Priority(state) => cursor = Some(state.clone()),
            Window::Attack(c) => {
                let base = d.plan_attackers(&mut a, c, true).ok()?;
                let plan = a.port.as_ref()?.attacks(&d.game, &a.lists, c, base);
                crate::mechanics::attacks(&mut a.events[actor.index()], &d.game, &plan);
                d.runner.respond_attackers(plan);
            }
            Window::Block(c) => {
                let base = d.plan_blockers(&mut a, c, true).ok()?;
                let plan = a.port.as_ref()?.blocks(&d.game, &a.lists, c, base);
                d.runner.respond_blockers(plan, actor);
            }
        }
        for _ in 0..MAX_STEPS {
            if cursor.is_none() {
                let game = &d.game;
                crate::ramp::observe(&mut a, game, game.turn.active_player);
                crate::prison::observe(&mut a, game);
                crate::control::observe(&mut a, game);
                crate::storm::observe(&mut a, game);
                crate::burn::observe(&mut a, game);
                crate::faeries::observe(&mut a, game);
                crate::grave_plan::observe(&mut a, game, game.turn.active_player);
                a.prompts.snapshot(game);
            }
            let result = d.step_with_cursor(&mut a, true, Some(&mut cursor)).ok()?;
            if result.is_some() || d.game.turn.turn_number > turn + horizon {
                let t = trace.borrow();
                if t.failed || t.index != path.len() {
                    return None;
                }
                let value = match result {
                    Some(GameResult::Winner(w)) => u8::from(w == actor) as f32,
                    Some(GameResult::Draw) => 0.5,
                    Some(GameResult::Remaining(_)) => return None,
                    None => self.policy.value.score(&d.game, actor)?,
                };
                return Some((value, t.next.clone()));
            }
        }
        None
    }
}

#[derive(Default)]
struct Replay {
    path: Vec<Pick>,
    index: usize,
    work: usize,
    inspected: bool,
    failed: bool,
    next: Option<Menu>,
}

fn select<'a>(first: &[Line], second: &'a [Line]) -> Option<&'a Line> {
    let mut best = None;
    let mut score = 0.;
    for b in second {
        let Some(a) = first
            .iter()
            .find(|a| a.choice == b.choice && a.next == b.next)
        else {
            continue;
        };
        let (x, y) = (a.value - first[0].value, b.value - second[0].value);
        let gain = (x + y) / 2.;
        if x.min(y) >= -0.01 && gain >= MARGIN && gain > score {
            best = Some(b);
            score = gain;
        }
    }
    best
}
