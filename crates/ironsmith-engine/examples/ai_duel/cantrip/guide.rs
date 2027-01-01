//! Local implementation of the guide-long policy in jepa_turn.py.
//! A checkpoint belongs to a single priority or combat window. Hypothetical
//! branches get their own decision hooks and cannot recurse into the guide.
#[path = "belief.rs"]
pub(crate) mod belief;
#[path = "ace.rs"]
pub(crate) mod ace;
#[path = "ace_value.rs"]
mod ace_value;
#[path = "hand_prior.rs"]
pub(crate) mod hand_prior;
#[path = "basilisk/mod.rs"]
mod basilisk;
#[path = "lethal.rs"]
mod lethal;
#[path = "attachment.rs"]
mod attachment;
#[path = "strategy.rs"]
mod strategy;
#[path = "race.rs"]
mod race;
#[path = "reader.rs"]
pub(crate) mod reader;
use crate::{
    Agent, CardDefinition, CardType, GameState, PlayerId, Rng, TriggerQueue, coach,
    duel::Duel,
    guide_value::Value,
    port::{Item, Observation, Port, Sequence},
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

/// Allow a smaller risk-adjusted gain after three sampled worlds.
pub(crate) const TUNED_CONFIRMATION: u32 = 4;

/// The arena starts from the frozen six-format baseline.
#[derive(Clone, Copy)]
pub(super) struct Knobs {
    /// Flags in spellbench/MANUAL.md. The UI enables only TUNED_CONFIRMATION.
    pub manual: u32,
    pub opening: bool,
    pub responses: bool,
    pub strategy: bool,
    pub proactive: bool,
    pub attachments: bool,
    /// Ace probes per game (menus searched outside the networks).
    pub budget: u32,
    /// Ensemble probes per game.
    pub probes: u32,
    /// Ace confirms a change after this many sampled worlds.
    pub worlds: u32,
    /// Proposals kept after the first world.
    pub keep: usize,
    /// Candidate moves scored in the first world.
    pub cands: usize,
    card_value: Option<&'static ace_value::Model>,
    blend: Option<&'static crate::guide_value::Blend>,
    lbs: Option<&'static belief::ActionValue>,
    retention: Option<&'static hand_prior::Prior>,
    /// Replacement leaf value heads (`value=PATH`).
    pub value: Option<&'static Value>,
    /// Name-free move scorer: the shipped one by default for IronSmith,
    /// `reader=PATH` for another, `reader=off` for none.
    pub reader: Option<&'static reader::Reader>,
    /// True when `reader=` was given (other policies then use it too).
    pub reader_set: bool,
    /// Bit flags. 1: the reader proposes Ace candidates. 2: it answers
    /// fallback menus where Ace kept the pilot's move. 4: it answers only
    /// fallback menus that no search compared.
    pub reader_mode: u32,
    /// Direct mode: the reader's move needs this probability (percent).
    pub reader_conf: u32,
}

impl Default for Knobs {
    fn default() -> Self {
        Self {
            manual: 0,
            opening: true,
            responses: true,
            strategy: true,
            proactive: true,
            attachments: true,
            budget: BUDGET,
            probes: 32,
            worlds: 3,
            keep: 2,
            cands: 5,
            card_value: None,
            blend: None,
            lbs: None,
            retention: None,
            value: None,
            reader: reader::Reader::shipped(),
            reader_set: false,
            reader_mode: 1,
            reader_conf: 60,
        }
    }
}

pub(crate) fn delegation(manual: u32) -> u8 {
    use crate::agent::{DELEGATE_CHOICES, DELEGATE_COMBAT, DELEGATE_TARGETS};
    u8::from(manual & 16 != 0) * DELEGATE_CHOICES
        | u8::from(manual & 64 != 0) * DELEGATE_COMBAT
        | u8::from(manual & 128 != 0) * DELEGATE_TARGETS
}

impl Knobs {
    /// `budget=288,worlds=5` etc. Unknown keys are errors.
    pub(super) fn parse(spec: &str) -> Result<Self, String> {
        Self::default().with_options(spec)
    }

    pub(super) fn with_options(mut self, spec: &str) -> Result<Self, String> {
        let k = &mut self;
        for kv in spec.split(',').filter(|s| !s.is_empty()) {
            let (key, v) = kv.split_once('=').ok_or_else(|| format!("bad knob {kv}"))?;
            if key == "value" {
                k.value = Some(Value::from_file(v)?);
                continue;
            }
            if key == "retention" {
                k.retention = Some(hand_prior::Prior::load(v)?);
                continue;
            }
            if key == "blend" {
                k.blend = Some(crate::guide_value::Blend::from_file(v)?);
                continue;
            }
            if key == "cardvalue" {
                k.card_value = Some(ace_value::Model::from_file(v)?);
                continue;
            }
            if key == "reader" {
                k.reader = match v {
                    "off" => None,
                    _ => Some(&*Box::leak(Box::new(reader::Reader::load(v)?))),
                };
                k.reader_set = true;
                continue;
            }
            let n: u32 = v.parse().map_err(|_| format!("bad knob {kv}"))?;
            match key {
                "manual" if n < 512 => k.manual = n,
                "proactive" => k.proactive = n != 0,
                "opening" => k.opening = n != 0,
                "responses" => k.responses = n != 0,
                "strategy" => k.strategy = n != 0,
                "attachments" => k.attachments = n != 0,
                "budget" => k.budget = n,
                "probes" => k.probes = n,
                "worlds" => k.worlds = n.max(2),
                "keep" => k.keep = n.max(1) as usize,
                "cands" => k.cands = n.max(1) as usize,
                "mode" => k.reader_mode = n,
                "conf" => k.reader_conf = n.min(100),
                _ => return Err(format!("unknown knob {key}")),
            }
        }
        Ok(self)
    }
}

struct Policy {
    knobs: Knobs,
    /// Reader text features by card name (empty without a reader).
    texts: BTreeMap<String, Vec<f32>>,
    tactical: bool,
    ensemble: bool,
    ace: Option<ace::Student>,
    defs: BTreeMap<String, CardDefinition>,
    value: &'static Value,
}

#[derive(Default)]
struct Stats {
    belief: [u32; 3],
    finish: std::collections::VecDeque<Pick>,
    attempts: u32,
    trials: u32,
    wins_found: u32,
    pooled: u32,
    fallbacks: u32,
    overrides: u32,
    probes: u32,
    scores: u32,
    changes: u32,
    seen: BTreeSet<u64>,
    /// Native telemetry: why a fallback menu was not searched, by first item.
    skips: BTreeMap<String, u32>,
    /// The label a teacher gave the current menu, for reader training.
    teacher: Option<Teacher>,
    /// Recorded menus (IRONSMITH_READER_RECORD).
    menus: Vec<serde_json::Value>,
    reader_moves: u32,
}

enum Teacher {
    /// Basilisk's blended logits in menu order.
    Basilisk(Vec<f32>),
    /// Ace's first-world rollout values by menu index (pilot's move included).
    Ace(Vec<(usize, f32)>),
}

fn recording() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("IRONSMITH_READER_RECORD").is_some())
}

fn kind(v: Item) -> &'static str {
    match v {
        Item::Pass => "pass",
        Item::Land(_) | Item::LandBack(_) => "land",
        Item::Cast(_) | Item::CastVia(..) => "cast",
        Item::Activate(..) => "activate",
        Item::Attack(..) => "attack",
        Item::Block(..) => "block",
        Item::Target(_) => "target",
        Item::Mode(_) => "mode",
        Item::Yes(_) => "yes",
        Item::Card(_) => "card",
        _ => "other",
    }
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
    pending: std::collections::VecDeque<Pick>,
}

// A simulated follow-up is eligible only if both trials and the real game
// agree on the prompt, public position, own hand and incumbent answer.
#[derive(Clone, PartialEq, Eq)]
struct Menu {
    actor: PlayerId,
    source: Option<ObjectId>,
    stack_card: Option<ObjectId>,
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

// The offline arena also runs the baseline policies.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PolicyKind {
    IronSmith,
    GuideLong,
    Ace,
    Basilisk,
}

impl Guide {
    #[allow(dead_code)] // The browser crate uses the shipped settings.
    pub(super) fn new(decks: [&[CardDefinition]; 2], kind: PolicyKind) -> Result<Self, String> {
        Self::with_knobs(decks, kind, Knobs::default())
    }

    pub(super) fn with_knobs(
        decks: [&[CardDefinition]; 2],
        kind: PolicyKind,
        mut knobs: Knobs,
    ) -> Result<Self, String> {
        let tactical = kind == PolicyKind::IronSmith;
        knobs.strategy &= tactical;
        knobs.responses &= tactical;
        if !tactical && !knobs.reader_set {
            // The shipped reader belongs to IronSmith; older policies stay as
            // they were measured.
            knobs.reader = None;
        }
        let ensemble = tactical || kind == PolicyKind::Basilisk;
        let ace = ensemble || kind == PolicyKind::Ace;
        let mut defs = BTreeMap::new();
        for d in decks.into_iter().flatten() {
            defs.entry(d.name().to_owned()).or_insert_with(|| d.clone());
        }
        Ok(Self {
            policy: Rc::new(Policy {
                knobs,
                texts: if knobs.reader.is_some() {
                    reader::deck_texts(decks.into_iter().flatten())
                } else {
                    BTreeMap::new()
                },
                tactical,
                ensemble,
                ace: ace.then(|| ace::Student::load(knobs.card_value)).transpose()?,
                defs,
                value: match knobs.value {
                    Some(v) => v,
                    None => Value::get()?,
                },
            }),
            stats: Default::default(),
        })
    }
    pub(super) fn belief_counts(&self) -> [u32; 3] {
        self.stats.borrow().belief
    }

    pub(super) fn counts(&self) -> [u32; 3] {
        let s = self.stats.borrow();
        [
            s.probes + s.attempts,
            s.scores + s.trials,
            s.changes + s.wins_found,
        ]
    }

    #[allow(dead_code)] // Detailed telemetry for the native runner.
    pub(super) fn finishes(&self) -> [u32; 3] {
        let s = self.stats.borrow();
        [s.attempts, s.trials, s.wins_found]
    }

    #[allow(dead_code)] // Native training data.
    pub(super) fn take_menus(&self) -> Vec<serde_json::Value> {
        std::mem::take(&mut self.stats.borrow_mut().menus)
    }

    #[allow(dead_code)] // Native telemetry.
    pub(super) fn reader_moves(&self) -> u32 {
        self.stats.borrow().reader_moves
    }

    #[allow(dead_code)] // Native telemetry.
    pub(super) fn skips(&self) -> BTreeMap<String, u32> {
        self.stats.borrow().skips.clone()
    }

    pub(super) fn coverage(&self) -> [u32; 3] {
        let s = self.stats.borrow();
        [s.pooled, s.fallbacks, s.overrides]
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
        // Browser decisions also enter here without the native agent callback.
        if let Some(obs) = a.port.as_ref().and_then(|port| port.observation.as_ref()) {
            obs.set(Observation::at(priority));
        }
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
        if (!self.policy.ensemble && self.stats.borrow().probes >= self.policy.knobs.budget)
            || g.turn.turn_number == 0
        {
            return;
        }
        let mut duel = Duel::new(g.clone());
        duel.runner = runner.clone();
        duel.queue = queue.clone();
        // The native arena installs a callback on the real agent. Simulated
        // players use only the direct policy, just as in browser games.
        let mut agent = a.clone();
        agent.guide = None;
        // Neither seat's private search should inherit the other's delegation.
        agent.forge_delegate = [delegation(self.policy.knobs.manual & 192); 2];
        agent.guide_runner = None;
        agent.seats = [agent.seats[ctx.player().index()]; 2];
        let root = RefCell::new(Root {
            duel,
            agent,
            actor: ctx.player(),
            window,
            policy: self.policy.clone(),
            prefix: vec![],
            pending: Default::default(),
        });
        let opportunity = (self.policy.tactical
            && self.policy.knobs.proactive
            && matches!(ctx, DecisionContext::Priority(_)))
        .then(|| ctx.clone());
        let stats = self.stats.clone();
        let obs = Rc::new(std::cell::Cell::new(Observation::at(priority)));
        a.port = Some(Box::new(Port {
            scratch: false,
            tactical_costs: self.policy.tactical,
            observation: self.policy.ensemble.then(|| obs.clone()),
            hook: Rc::new(move |g, _, actor, source, items, base, seq| {
                let mut root = root.borrow_mut();
                if actor != root.actor || root.duel.game.turn.turn_number != g.turn.turn_number {
                    return base;
                }
                if root.prefix.len() >= 40 {
                    let key = format!("prefix/{}", kind(items[base]));
                    *stats.borrow_mut().skips.entry(key).or_default() += 1;
                    return base;
                }
                let menu = Menu {
                    actor,
                    source,
                    stack_card: strategy::stack_card(g, source),
                    items: items.to_vec(),
                    base,
                    view: fingerprint(g, actor),
                };
                let mut stats = stats.borrow_mut();
                stats.teacher = None;
                let fallback = std::cell::Cell::new(false);
                let pick = if root.policy.tactical
                    && let Some(i) = root.finish(g, &menu, &mut stats)
                {
                    i
                } else if root.policy.tactical
                    && root
                        .pending
                        .front()
                        .is_some_and(|(expected, _)| {
                            expected == &menu
                                || (root.policy.knobs.strategy && strategy::same_prompt(expected, &menu))
                        })
                {
                    root.decide(g, &menu, &mut stats)
                } else if root.policy.knobs.manual & 256 != 0
                    && root.prefix.is_empty()
                    && let Some(ctx) = &opportunity
                    && let Some(i) = strategy::develop(g, &menu, ctx, &root.agent)
                {
                    i
                } else if root.policy.knobs.strategy
                    && let Some(i) = strategy::decision(g, &menu, root.policy.knobs.responses)
                {
                    root.pending.clear();
                    i
                } else if root.prefix.is_empty()
                    && let Some(ctx) = &opportunity
                    && let Some(i) = strategy::opportunity(g, &menu, ctx, &root.agent, root.policy.knobs.responses)
                {
                    i
                } else if root.policy.ensemble {
                    root.pending.clear();
                    let pick = root.ensemble(g, &menu, &mut stats, obs.get(), seq);
                    fallback.set(!matches!(stats.teacher, Some(Teacher::Basilisk(_))));
                    pick
                } else {
                    root.decide(g, &menu, &mut stats)
                };
                // Mode 4: only where no search compared moves (no Ace values).
                let unsearched = !matches!(stats.teacher, Some(Teacher::Ace(_)));
                let direct = root.policy.knobs.reader_mode & 2 != 0
                    || (root.policy.knobs.reader_mode & 4 != 0 && unsearched);
                let pick = if fallback.get() && pick == menu.base && direct {
                    match root.reader_pick(g, &menu) {
                        Some(r) => {
                            stats.reader_moves += 1;
                            r
                        }
                        None => pick,
                    }
                } else {
                    pick
                };
                let pick = if root.policy.knobs.responses {
                    strategy::reserve_trick(g, &menu, pick)
                } else {
                    pick
                };
                let pick = if root.policy.tactical && root.policy.knobs.attachments {
                    attachment::choose(g, &menu, pick)
                } else {
                    pick
                };
                let pick = if root.policy.knobs.manual & 1 != 0 {
                    strategy::tempo(g, &menu, pick)
                } else {
                    pick
                };
                if recording() {
                    root.record(g, &menu, pick, &mut stats);
                }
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
        if let Some((menu, pick)) = self.pending.pop_front() {
            if menu == *m || (self.policy.knobs.strategy && strategy::same_prompt(&menu, m)) {
                stats.changes += u32::from(pick != m.base);
                return pick;
            }
            self.pending.clear();
        }
        let skip = |stats: &mut Stats, why: &str| {
            *stats.skips.entry(format!("{why}/{}", kind(m.items[m.base]))).or_default() += 1;
            m.base
        };
        if stats.probes >= self.policy.knobs.budget {
            return skip(stats, "budget");
        }
        let mut choices = if let Some(student) = self.policy.ace.as_ref() {
            ace::candidates(student, g, m, self.policy.knobs.cands)
        } else {
            alternatives(g, m)
        };
        if self.policy.knobs.reader_mode & 1 != 0 {
            // The reader's two best moves get verified by the same search.
            for i in self.reader_top(g, m, 2).into_iter().rev() {
                if !choices.contains(&i) {
                    choices.insert(0, i);
                }
            }
        }
        if choices.is_empty() {
            return skip(stats, "none");
        }
        let first = m.items[m.base];
        let mut h = DefaultHasher::new();
        g.turn.turn_number.hash(&mut h);
        if self.policy.ace.is_some() {
            m.source.hash(&mut h);
            m.view.hash(&mut h);
        }
        if first == Item::Pass {
            g.turn.step.hash(&mut h);
        }
        format!("{:?}", m.items).hash(&mut h);
        if !stats.seen.insert(h.finish()) {
            return skip(stats, "seen");
        }
        *stats.skips.entry(format!("searched/{}", kind(first))).or_default() += 1;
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
        if self.policy.ace.is_some() {
            // When deciding to wait or activate on the main phase, include
            // the opponent's reply and a possible swing back.
            let horizon = if g.turn.step.is_none()
                && g.turn.active_player == m.actor
                && matches!(first, Item::Pass | Item::Activate(..))
            {
                1
            } else {
                horizon
            };
            return self.race(g, m, &choices, horizon, stats);
        }
        let extend = combat(first) || cast(first) || first == Item::Pass;
        let mut rng = Rng(m.view ^ 0x9513_19c0_1543_912d);
        let mut previous: Option<Vec<Line>> = None;
        let defs = self
            .policy
            .defs
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        let rates = self.opposing_rates();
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
                rates.as_ref(),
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
                let Some(Rollout { value, next, .. }) = self.rollout(&sample, &path, horizon)
                else {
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
                        if let Some(Rollout { value, .. }) = self.rollout(&sample, &path, horizon) {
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
                    self.pending.extend(best.next.clone());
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

    fn rollout(&self, g: &GameState, path: &[Pick], horizon: u32) -> Option<Rollout> {
        self.playout(g, path, horizon, false, None)
    }

    fn playout(
        &self,
        g: &GameState,
        path: &[Pick],
        horizon: u32,
        ensemble: bool,
        line: Option<Rc<RefCell<lethal::Plan>>>,
    ) -> Option<Rollout> {
        let mut d = Duel::new(g.clone());
        d.runner = self.duel.runner.clone();
        d.queue = self.duel.queue.clone();
        let mut a = self.agent.clone();
        let trace = Rc::new(RefCell::new(Replay {
            path: path.to_vec(),
            ..Default::default()
        }));
        let tactical = line.is_some();
        let policy = self.policy.clone();
        let script = trace.clone();
        let stop = trace.clone();
        let actor = self.actor;
        let turn = g.turn.turn_number;
        let obs = Rc::new(std::cell::Cell::new(Observation::default()));
        a.port = Some(Box::new(Port {
            scratch: false,
            tactical_costs: tactical,
            observation: ensemble.then(|| obs.clone()),
            expanded: [true; 2],
            full: true,
            independent_combat: true,
            safe: vec![],
            end: None,
            suspended: Rc::new(move || {
                let t = stop.borrow();
                t.failed || t.leaf.is_some()
            }),
            hook: Rc::new(move |g, _, p, source, items, base, seq| {
                let mut t = script.borrow_mut();
                t.work += 1;
                if t.work > MAX_STEPS {
                    t.failed = true;
                    return base;
                }
                if ensemble && t.index >= t.path.len() {
                    if let Some(plan) = &line {
                        if g.turn.turn_number != turn || !plan.borrow().active(g) {
                            t.failed = true;
                            return base;
                        }
                        if p != actor {
                            return basilisk::simulated(g, p, source, items, base, obs.get(), seq);
                        }
                        return plan.borrow_mut().choose(g, p, source, items, base);
                    }
                    // Only count decisions after replaying the live prefix.
                    // The cut is taken before the next move by the root actor.
                    let depth = t.work - t.index;
                    if p == actor && depth >= horizon as usize {
                        t.leaf = basilisk::evaluate(
                            g,
                            p,
                            policy.ace.as_ref().unwrap(),
                            source,
                            items,
                            obs.get(),
                            seq,
                        );
                        t.failed = t.leaf.is_none();
                        return base;
                    }
                    if depth > horizon as usize + 12 {
                        t.failed = true;
                        return base;
                    }
                    return basilisk::simulated(g, p, source, items, base, obs.get(), seq);
                }
                if t.index >= t.path.len() && t.inspected {
                    if policy.knobs.strategy
                        && p == actor
                        && matches!(items[base], Item::Cast(_) | Item::Target(_))
                    {
                        let follow = Menu {
                            actor: p,
                            source,
                            stack_card: None,
                            items: items.to_vec(),
                            base,
                            view: 0,
                        };
                        return strategy::decision(g, &follow, policy.knobs.responses).unwrap_or(base);
                    }
                    return base;
                }
                let menu = Menu {
                    actor: p,
                    source,
                    stack_card: strategy::stack_card(g, source),
                    items: items.to_vec(),
                    base,
                    view: fingerprint(g, p),
                };
                if let Some((expected, pick)) = t.path.get(t.index).cloned() {
                    if expected != menu
                        && !(policy.knobs.strategy && strategy::same_prompt(&expected, &menu))
                    {
                        t.failed = true;
                        return base;
                    }
                    t.index += 1;
                    return pick;
                }
                if !t.inspected && p == actor && g.turn.turn_number == turn {
                    t.next = Some(menu.clone());
                }
                t.inspected = true;
                if policy.knobs.strategy && p == actor {
                    strategy::decision(g, &menu, policy.knobs.responses).unwrap_or(base)
                } else {
                    base
                }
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
            let result = d.step_with_cursor(&mut a, true, Some(&mut cursor));
            if ensemble && let Some(value) = trace.borrow().leaf {
                return Some(Rollout {
                    value,
                    next: None,
                    won_this_turn: false,
                });
            }
            let result = result.ok()?;
            if tactical && (trace.borrow().failed || d.game.turn.turn_number != turn) {
                return None;
            }
            if result.is_some() || (!ensemble && d.game.turn.turn_number > turn + horizon) {
                let t = trace.borrow();
                if t.failed || t.index != path.len() {
                    return None;
                }
                let value = match result {
                    Some(GameResult::Winner(w)) => u8::from(w == actor) as f32,
                    Some(GameResult::Draw) => 0.5,
                    Some(GameResult::Remaining(_)) => return None,
                    None if self.policy.knobs.blend.is_some() => {
                        let blend = self.policy.knobs.blend?;
                        let student = self.policy.ace.as_ref()?;
                        let cards = student.blend(&d.game, actor, 0., 1.)?;
                        self.policy.value.contextual(&d.game, actor, cards, blend)?
                    }
                    None => {
                        let guide = if self.policy.knobs.manual & 32 != 0 {
                            self.policy.value.pressure(&d.game, actor)?
                        } else {
                            self.policy.value.score_sample(&d.game, actor)?
                        };
                        if let Some(student) = &self.policy.ace {
                            if self.policy.knobs.manual & 2 != 0 {
                                student.blend(&d.game, actor, guide, 0.15)?
                            } else {
                                student.evaluate(&d.game, actor, guide)?
                            }
                        } else {
                            guide
                        }
                    }
                };
                return Some(Rollout {
                    value,
                    next: t.next.clone(),
                    won_this_turn: matches!(result, Some(GameResult::Winner(w)) if w == actor)
                        && d.game.turn.turn_number == turn,
                });
            }
        }
        None
    }
}

impl Root {
    fn reader_logits(&self, g: &GameState, m: &Menu) -> Option<Vec<f32>> {
        let reader = self.policy.knobs.reader?;
        let state = self.policy.value.features(g, m.actor)?;
        reader.score(g, m.actor, m.source, &m.items, m.base, &state, &self.policy.texts)
    }

    fn reader_top(&self, g: &GameState, m: &Menu, n: usize) -> Vec<usize> {
        let Some(logits) = self.reader_logits(g, m) else {
            return vec![];
        };
        let mut order: Vec<usize> = (0..logits.len()).filter(|&i| i != m.base).collect();
        order.sort_by(|&a, &b| logits[b].total_cmp(&logits[a]));
        order.truncate(n);
        order
    }

    /// The reader's move when it clearly prefers it to the pilot's.
    fn reader_pick(&self, g: &GameState, m: &Menu) -> Option<usize> {
        let logits = self.reader_logits(g, m)?;
        let top = (0..logits.len()).max_by(|&a, &b| logits[a].total_cmp(&logits[b]))?;
        let z: f32 = logits.iter().map(|l| (l - logits[top]).exp()).sum();
        (top != m.base && 100. / z >= self.policy.knobs.reader_conf as f32).then_some(top)
    }

    fn record(&self, g: &GameState, m: &Menu, pick: usize, stats: &mut Stats) {
        let Some(state) = self.policy.value.features(g, m.actor) else {
            return;
        };
        let name = |id: Option<ObjectId>| id.and_then(|id| g.object(id)).map(|o| o.name.to_string());
        let round = |v: &[f32]| v.iter().map(|x| (x * 1e3).round() / 1e3).collect::<Vec<_>>();
        let items: Vec<_> = (0..m.items.len())
            .map(|i| {
                let (obj, other) = reader::touched(g, m.source, m.items[i]);
                let f = reader::item_features(g, m.actor, m.source, &m.items, m.base, i);
                serde_json::json!({"f": round(&f), "o": name(obj), "s": name(other)})
            })
            .collect();
        let (teacher, y) = match stats.teacher.take() {
            Some(Teacher::Basilisk(l)) => ("basilisk", serde_json::json!(round(&l))),
            Some(Teacher::Ace(q)) => ("ace", serde_json::json!(q)),
            None => ("pilot", serde_json::json!(m.base)),
        };
        stats.menus.push(serde_json::json!({
            "turn": g.turn.turn_number, "seat": m.actor.index(), "base": m.base, "pick": pick,
            "state": round(&state), "items": items, "t": teacher, "y": y,
        }));
    }
}

struct Rollout {
    value: f32,
    next: Option<Menu>,
    won_this_turn: bool,
}

#[derive(Default)]
struct Replay {
    leaf: Option<f32>,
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
