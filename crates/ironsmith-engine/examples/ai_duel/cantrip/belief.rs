//! Experimental arena policy. Train Q(observation, legal action) on completed
//! self-play games. Verify a proposal against the incumbent on paired worlds.
use super::{GameState, Menu, Rng, Root, Stats, cast, coach, combat, race::Evidence, reader};

const INPUT: usize = 224 + reader::ITEM;
const WIDTH: usize = 32;

pub(super) struct ActionValue {
    hidden: Vec<Vec<f32>>,
    bias: [f32; WIDTH],
    output: [f32; WIDTH],
    offset: f32,
}

impl ActionValue {
    pub(super) fn load(path: &str) -> Result<&'static Self, String> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let mut obj: serde_json::Value =
            serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        let model = Self {
            hidden: serde_json::from_value(obj["w"].take()).map_err(|e| e.to_string())?,
            bias: serde_json::from_value(obj["b"].take()).map_err(|e| e.to_string())?,
            output: serde_json::from_value(obj["v"].take()).map_err(|e| e.to_string())?,
            offset: serde_json::from_value(obj["c"].take()).map_err(|e| e.to_string())?,
        };
        let (x, y): (Vec<f32>, f32) =
            serde_json::from_value(obj["check"].take()).map_err(|e| e.to_string())?;
        if obj["schema"] != "duel-action-v1"
            || model.hidden.len() != WIDTH
            || model.hidden.iter().any(|row| row.len() != INPUT)
            || x.len() != INPUT
            || model
                .hidden
                .iter()
                .flatten()
                .chain(&model.bias)
                .chain(&model.output)
                .chain([&model.offset, &y])
                .chain(&x)
                .any(|v| !v.is_finite())
            || (model.score(&x) - y).abs() > 1e-5
        {
            return Err("invalid action value network or inference check".into());
        }
        Ok(Box::leak(Box::new(model)))
    }

    fn action(&self, g: &GameState, m: &Menu, state: &[f32; 224], i: usize) -> f32 {
        let mut x = [0.; INPUT];
        x[..state.len()].copy_from_slice(state);
        x[state.len()..].copy_from_slice(&reader::item_features(
            g, m.actor, m.source, &m.items, m.base, i,
        ));
        self.score(&x)
    }

    fn score(&self, x: &[f32]) -> f32 {
        let mut z = self.offset;
        for (i, row) in self.hidden.iter().enumerate() {
            let h = self.bias[i] + row.iter().zip(x).map(|(a, b)| a * b).sum::<f32>();
            z += self.output[i] * h.max(0.);
        }
        1. / (1. + (-z).exp())
    }
}

impl Root {
    // Training only. Seed from visible information to replay exploration.
    pub(super) fn explore(
        &self,
        g: &GameState,
        m: &Menu,
        logits: &[f32],
        base: usize,
    ) -> Option<usize> {
        explore(g, m, logits, base, self.policy.knobs.lbs, || {
            self.policy.value.features(g, m.actor)
        })
    }
}

fn explore(
    g: &GameState,
    m: &Menu,
    logits: &[f32],
    base: usize,
    net: Option<&ActionValue>,
    features: impl FnOnce() -> Option<[f32; 224]>,
) -> Option<usize> {
    if !m.items.iter().any(|&v| cast(v) || combat(v)) {
        return None;
    }
    let options: Vec<_> = (0..logits.len())
        .filter(|&i| logits[base] - logits[i] < 3.5)
        .collect();
    if options.len() < 2 {
        return None;
    }
    let mut rng = Rng(m.view ^ 0x1a4e_6587_23ff_50cb);
    if rng.next() % 10 == 0 {
        return Some(options[rng.next() as usize % options.len()]);
    }
    let net = net?;
    let state = features()?;
    options
        .into_iter()
        .map(|i| (i, net.action(g, m, &state, i)))
        .max_by(|a, b| {
            a.1.total_cmp(&b.1)
                .then_with(|| (a.0 == base).cmp(&(b.0 == base)))
        })
        .map(|x| x.0)
}

impl Root {
    pub(super) fn belief_search(
        &self,
        g: &GameState,
        m: &Menu,
        stats: &mut Stats,
        logits: &[f32],
        base: usize,
        net: &ActionValue,
    ) -> Option<usize> {
        if stats.belief[0] >= 4 || !m.items.iter().any(|&v| cast(v) || combat(v)) {
            return None;
        }
        let state = self.policy.value.features(g, m.actor)?;
        // Limit extrapolation to plausible actions under the UI policy.
        let (alt, estimate) = (0..logits.len())
            .filter(|&i| i != base && logits[base] - logits[i] < 3.5)
            .map(|i| (i, net.action(g, m, &state, i)))
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        let prior = (estimate - net.action(g, m, &state, base)).clamp(-0.1, 0.1);
        let rates = self.opposing_rates()?;
        let defs = self
            .policy
            .defs
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        let evidence = coach::Evidence::at(&self.duel.game, &self.agent.lists, self.actor.index());
        let _settings = crate::planner::AnalysisSettings::enter();
        let mut rng = Rng(m.view ^ 0x45fe_e982_d6f4_eacd);
        let mut paired = Evidence::default();
        stats.belief[0] += 1;
        stats.probes += 1;
        let n = self.policy.knobs.worlds;
        for _ in 0..n {
            let seed = rng.next();
            let Ok(mut world) = coach::sample_visible(
                &self.duel.game,
                &self.agent.lists,
                &defs,
                self.actor.index(),
                Rng(seed),
                1.,
                Some(&rates),
                true,
                Some(&evidence),
            ) else {
                return Some(base);
            };
            world.set_random_seed(seed);
            let score = |choice| {
                let mut path = self.prefix.clone();
                path.push((m.clone(), choice));
                // horizon 1 stops as the second subsequent turn begins.
                self.rollout(&world, &path, 1).map(|r| r.value)
            };
            let (Some(a), Some(b)) = (score(base), score(alt)) else {
                return Some(base);
            };
            stats.scores += 2;
            stats.belief[1] += 1;
            paired.add(a, b);
        }
        // Count the clipped Q difference as one extra observation. Require
        // positive simulated evidence even if the action prior is confident.
        if paired.rank() > 0. && (paired.rank() * n as f32 + prior) / (n + 1) as f32 >= 0.024 {
            stats.changes += 1;
            stats.belief[2] += 1;
            Some(alt)
        } else {
            Some(base)
        }
    }
}

#[path = "transformer_record.rs"]
mod transformer_record;

// Training never branches. Keep the same menu boundaries as Guide::prepare
// without cloning a Duel, the pilot, or a priority cursor for every choice.
#[derive(Clone, Copy)]
pub(crate) struct Trainer {
    tokens: bool,
    live: bool,
    pub full: bool,
    value: &'static crate::guide_value::Value,
    net: Option<&'static ActionValue>,
}

#[derive(Default)]
pub(crate) struct Examples {
    pub seed: u64,
    #[cfg(unix)]
    pub socket: Option<std::os::unix::net::UnixStream>,
    last: [u32; 2],
    pub positions: Vec<serde_json::Value>,
    pub rows: [Vec<Vec<f32>>; 2],
    pub coverage: [[usize; 3]; 2],
}

impl Trainer {
    pub(crate) fn load(value: &str, net: Option<&String>) -> Result<Self, String> {
        Ok(Self {
            full: cfg!(unix)
                && std::env::var_os("IRONSMITH_TRANSFORMER_FULL").is_some()
                && std::env::var_os("IRONSMITH_TRANSFORMER_SOCKET").is_some(),
            live: cfg!(unix) && std::env::var_os("IRONSMITH_TRANSFORMER_SOCKET").is_some(),
            tokens: std::env::var_os("IRONSMITH_TRANSFORMER_RECORD").is_some(),
            value: crate::guide_value::Value::from_file(value)?,
            net: net.map(|p| ActionValue::load(p)).transpose()?,
        })
    }

    pub fn record_expert(
        &self,
        log: &mut Examples,
        g: &GameState,
        actor: super::PlayerId,
        source: Option<super::ObjectId>,
        items: &[super::Item],
        pick: usize,
    ) {
        if items.len() < 2 {
            return;
        }
        assert!(pick < items.len());
        let state = self.value.features(g, actor).unwrap_or([0.; 224]);
        let mut row = transformer_record::position(g, actor, source, items, &state, true)
            .expect("expert menu");
        row["pick"] = pick.into();
        log.positions.push(row);
    }

    pub fn decide(
        &self,
        log: &mut Examples,
        g: &GameState,
        actor: super::PlayerId,
        source: Option<super::ObjectId>,
        items: &[super::Item],
        teacher: usize,
    ) -> usize {
        #[cfg(unix)]
        {
            let state = self.value.features(g, actor).unwrap_or([0.; 224]);
            let row = transformer_record::position(g, actor, source, items, &state, true)
                .expect("full menu");
            let pick = transformer_record::infer(log, &row, items.len())
                .expect("unscored transformer menu");
            log.positions.push(serde_json::json!([
                actor.index(),
                pick,
                teacher,
                transformer_record::labels(g, actor.index())
            ]));
            return pick;
        }
        #[cfg(not(unix))]
        teacher
    }

    pub(crate) fn attach(
        self,
        agent: &mut crate::Agent<'_>,
        log: super::Rc<super::RefCell<Examples>>,
    ) {
        use super::{DecisionContext, Observation, Port, Rc, basilisk, fingerprint};
        use std::cell::Cell;
        agent.guide = Some(Rc::new(move |a, g, runner, _, priority, ctx| {
            if let Some(obs) = a.port.as_ref().and_then(|p| p.observation.as_ref()) {
                obs.set(Observation::at(priority));
            }
            if !self.full {
                match ctx {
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
                    }
                    DecisionContext::Attackers(_) | DecisionContext::Blockers(_) => (),
                    _ => return,
                }
                a.port = None;
                if runner.is_none() || g.turn.turn_number == 0 {
                    return;
                }
            }
            let turn = g.turn.turn_number;
            let player = ctx.player();
            let obs = Rc::new(Cell::new(Observation::at(priority)));
            let depth = Cell::new(0);
            let log = log.clone();
            a.port = Some(Box::new(Port {
                tactical_costs: false,
                observation: Some(obs.clone()),
                full: true,
                independent_combat: true,
                expanded: [true; 2],
                safe: vec![],
                end: None,
                suspended: Rc::new(|| false),
                hook: Rc::new(move |g, _, actor, source, items, base, seq| {
                    if actor != player
                        || (!self.full && (turn != g.turn.turn_number || depth.get() >= 40))
                    {
                        return base;
                    }
                    depth.set(depth.get() + 1);
                    let seat = actor.index();
                    let mut log = log.borrow_mut();
                    let state = self.value.features(g, actor);
                    let choice = if let Some((scores, _)) =
                        basilisk::scores(g, actor, source, items, true, obs.get(), seq)
                    {
                        let best = basilisk::best(&scores);
                        log.coverage[seat][0] += 1;
                        log.coverage[seat][2] += usize::from(best != base);
                        let menu = Menu {
                            actor,
                            source,
                            items: items.to_vec(),
                            base,
                            view: fingerprint(g, actor),
                            stack_card: None,
                        };
                        explore(g, &menu, &scores, best, self.net, || state).unwrap_or(best)
                    } else {
                        log.coverage[seat][1] += 1;
                        base
                    };
                    if self.full {
                        return if items.len() > 1 {
                            self.decide(&mut log, g, actor, source, items, choice)
                        } else {
                            base
                        };
                    }
                    if items.len() > 1
                        && let Some(state) = state
                    {
                        if self.tokens || self.live {
                            if self.live && log.last[seat] == turn {
                                return choice;
                            }
                            if let Some(mut row) =
                                transformer_record::position(g, actor, source, items, &state, false)
                            {
                                #[cfg(unix)]
                                if self.live {
                                    if let Some(pick) =
                                        transformer_record::infer(&mut log, &row, items.len())
                                    {
                                        log.last[seat] = turn;
                                        log.positions.push(serde_json::json!([
                                            seat,
                                            pick,
                                            choice,
                                            transformer_record::labels(g, seat)
                                        ]));
                                        return pick;
                                    }
                                    return choice;
                                }
                                row["pick"] = choice.into();
                                row["hand_labels"] =
                                    serde_json::json!(transformer_record::labels(g, seat));
                                log.positions.push(row);
                            }
                            return choice;
                        }
                        let action = reader::item_features(g, actor, source, items, base, choice);
                        log.rows[seat].push(
                            state
                                .into_iter()
                                .chain(action)
                                .map(|v| (v * 1000.).round() / 1000.)
                                .collect(),
                        );
                    }
                    choice
                }),
            }));
        }));
    }
}
