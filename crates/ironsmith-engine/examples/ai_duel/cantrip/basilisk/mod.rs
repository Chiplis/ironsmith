//! Basilisk 4/3 in IronSmith. Search only the current actor's sampled worlds.
//! Both the live and simulated decisions come from the engine's legal menu.
use super::{
    GameState, Item, Menu, ObjectId, PlayerId, Rng, Root, Stats, Step, coach, race::Evidence,
};
use super::{Observation, Sequence};
use net::Net;
mod encode;
mod net;


pub(super) fn best(logits: &[f32]) -> usize {
    (0..logits.len())
        .max_by(|&i, &j| logits[i].total_cmp(&logits[j]).then(j.cmp(&i)))
        .unwrap()
}

// Treat the two logits for a blocker and attacker as log odds of
// inclusion. Decline is the zero baseline in the engine menu.
fn map_rows(items: &[Item], scores: Vec<f32>) -> Option<Vec<f32>> {
    if matches!(items.first(), Some(Item::Block(_, None))) {
        if scores.len() != 2 * (items.len() - 1) {
            return None;
        }
        return Some(
            std::iter::once(0.)
                .chain(scores.chunks_exact(2).map(|x| x[1] - x[0]))
                .collect(),
        );
    }
    (items.len() == scores.len()).then_some(scores)
}

pub(super) fn scores(
    g: &GameState,
    p: PlayerId,
    source: Option<ObjectId>,
    items: &[Item],
    both: bool,
    obs: Observation,
    seq: Option<Sequence>,
) -> Option<(Vec<f32>, f32)> {
    let input = encode::project(g, p, source, items, obs, seq, true)?;
    let primary = Net::four().score(&input);
    let mut logits = primary.logits;
    if both {
        let secondary = Net::three().score(&input);
        for (x, y) in logits.iter_mut().zip(secondary.logits) {
            *x = 0.8 * *x + 0.2 * y;
        }
    }
    Some((map_rows(items, logits)?, primary.value))
}

pub(super) fn simulated(
    g: &GameState,
    p: PlayerId,
    source: Option<ObjectId>,
    items: &[Item],
    base: usize,
    obs: Observation,
    seq: Option<Sequence>,
) -> usize {
    scores(g, p, source, items, false, obs, seq).map_or(base, |(v, _)| best(&v))
}

pub(super) fn evaluate(
    g: &GameState,
    p: PlayerId,
    student: &super::ace::Student,
    source: Option<ObjectId>,
    items: &[Item],
    obs: Observation,
    seq: Option<Sequence>,
) -> Option<f32> {
    let input = encode::project(g, p, source, items, obs, seq, false)?;
    let teacher = ((Net::four().score(&input).value + 1.) * 0.5).clamp(0., 1.);
    if !g.stack.is_empty() {
        return Some(teacher);
    }
    Some(student.blend(g, p, teacher, 0.15).unwrap_or(teacher))
}

impl Root {
    pub(super) fn ensemble(
        &mut self,
        g: &GameState,
        m: &Menu,
        stats: &mut Stats,
        obs: Observation,
        seq: Option<Sequence>,
    ) -> usize {
        let Some((logits, value)) = scores(g, m.actor, m.source, &m.items, true, obs, seq) else {
            stats.fallbacks += 1;
            // An unsupported reference has no learned move score. Compare
            // the pilot against Ace's alternatives using the original engine.
            return if self.policy.tactical {
                self.decide(g, m, stats)
            } else {
                m.base
            };
        };
        stats.pooled += 1;
        stats.teacher = Some(super::Teacher::Basilisk(logits.clone()));
        let base = best(&logits);
        stats.overrides += u32::from(base != m.base);
        if stats.probes >= self.policy.knobs.probes || value.abs() > 0.96 {
            return base;
        }
        let mut lines: Vec<_> = (0..logits.len())
            .filter(|&i| i != base && logits[base] - logits[i] < 3.5)
            .map(|i| (i, Evidence::default()))
            .collect();
        lines.sort_by(|a, b| logits[b.0].total_cmp(&logits[a.0]));
        lines.truncate(2);
        if lines.is_empty() {
            return base;
        }
        stats.probes += 1;
        let defs = self
            .policy
            .defs
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        let rates = self.opposing_rates();
        let evidence = coach::Evidence::at(&self.duel.game, &self.agent.lists, self.actor.index());
        let _settings = crate::planner::AnalysisSettings::enter();
        let mut rng = Rng(m.view ^ 0xb5d2_69ad_0931_a186);
        for round in 0..3 {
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
                break;
            };
            sample.set_random_seed(salt);
            let score = |choice| {
                let mut path = self.prefix.clone();
                path.push((m.clone(), choice));
                self.playout(&sample, &path, if round == 0 { 7 } else { 14 }, true, None)
                    .map(|s| s.value)
            };
            let Some(reference) = score(base) else { break };
            stats.scores += 1;
            lines.retain_mut(|(choice, e)| {
                let Some(result) = score(*choice) else {
                    return false;
                };
                stats.scores += 1;
                e.add(reference, result);
                e.rank() > 0.009
            });
            lines.sort_by(|a, b| b.1.rank().total_cmp(&a.1.rank()));
            let Some(&(pick, ev)) = lines.first() else {
                break;
            };
            if round >= 1 && (ev.rank() >= 0.09 || round == 2) {
                if ev.confirmed() {
                    stats.changes += 1;
                    return pick;
                }
                break;
            }
            if round == 1 {
                lines.truncate(1)
            }
        }
        base
    }
}
