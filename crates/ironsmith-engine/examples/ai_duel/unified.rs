//! Shared strategic evaluator for spending, defensive timing and damage targets.
//! All action features precede the decision. Only the offline lab supplies labels.
use crate::{Agent, GameState, PlayerId, Seat, academy::payoff, cards, horizon::Row};
use serde_json::{Value, json};

pub const N: usize = 48;
pub type Input = [f32; N];
const OUTPUT: usize = 5;
struct Layer {
    w: Vec<Vec<f32>>,
    b: Vec<f32>,
}
impl Layer {
    fn read(v: &Value, inputs: usize, outputs: usize) -> Result<Self, String> {
        let w: Vec<Vec<f32>> = serde_json::from_value(v["w"].clone()).map_err(|e| e.to_string())?;
        let b: Vec<f32> = serde_json::from_value(v["b"].clone()).map_err(|e| e.to_string())?;
        if w.len() != outputs
            || b.len() != outputs
            || w.iter().any(|r| r.len() != inputs)
            || !w
                .iter()
                .flatten()
                .chain(&b)
                .all(|x| x.is_finite() && x.abs() <= 100.)
        {
            return Err("invalid strategic layer".into());
        }
        Ok(Self { w, b })
    }
    fn apply<const M: usize>(&self, x: &[f32], relu: bool) -> [f32; M] {
        std::array::from_fn(|i| {
            let z = self.w[i]
                .iter()
                .zip(x)
                .fold(self.b[i], |a, (w, x)| a + w * x);
            if relu { z.max(0.) } else { z }
        })
    }
}
pub struct Head {
    first: Layer,
    second: Layer,
    output: Layer,
    margin: [f32; 3],
}
impl Head {
    pub fn parse(v: &Value) -> Result<Self, String> {
        if v["schema"] != "ironsmith-unified-v1" {
            return Err("unknown unified schema".into());
        }
        let margin: [f32; 3] =
            serde_json::from_value(v["margins"].clone()).map_err(|e| e.to_string())?;
        if !margin
            .iter()
            .all(|m| m.is_finite() && (0.0..=10.).contains(m))
        {
            return Err("invalid unified margins".into());
        }
        let h = Self {
            first: Layer::read(&v["first"], N, 64)?,
            second: Layer::read(&v["second"], 64, 32)?,
            output: Layer::read(&v["output"], 32, OUTPUT)?,
            margin,
        };
        let checks: Vec<(Vec<f32>, [f32; OUTPUT])> =
            serde_json::from_value(v["checks"].clone()).map_err(|e| e.to_string())?;
        if checks.len() < 3 {
            return Err("missing unified parity checks".into());
        }
        for (x, y) in checks {
            if x.len() != N
                || !x.iter().all(|x| x.is_finite())
                || h.predict(&x).iter().zip(y).any(|(p, q)| {
                    !p.is_finite() || !q.is_finite() || (p - q).abs() > 0.0003 * (1. + q.abs())
                })
            {
                return Err("unified parity failure".into());
            }
        }
        Ok(h)
    }
    // Policy logit, final win, search return, incoming damage, creature loss.
    fn predict(&self, x: &[f32]) -> [f32; OUTPUT] {
        let z = self.first.apply::<64>(x, true);
        let mut y = self
            .output
            .apply::<OUTPUT>(&self.second.apply::<32>(&z, true), false);
        for j in [1, 3, 4] {
            y[j] = 1. / (1. + (-y[j]).exp());
        }
        y[2] = y[2].tanh();
        y
    }
    fn rank(&self, rows: &[Input], kind: usize, base: usize) -> usize {
        let score = |x: &Input| {
            let [policy, win, value, hit, loss] = self.predict(x);
            policy + 2. * win + value - 0.35 * hit - 0.15 * loss
        };
        let mut best = score(&rows[base]) + self.margin[kind];
        let mut choice = base;
        for (i, r) in rows.iter().enumerate() {
            let z = score(r);
            if z > best {
                best = z;
                choice = i;
            }
        }
        choice
    }
}

#[derive(Clone)]
pub struct Menu {
    pub rows: Vec<Input>,
    pub pick: usize,
    pub turn: u32,
    pub life: i32,
    pub creatures: Vec<ironsmith::ObjectId>,
}
#[derive(Clone, Default)]
pub struct Study {
    pub request: Option<(usize, usize)>,
    pub force: Option<usize>,
    pub first: Option<Menu>,
    pub recorded: Vec<Value>,
}
impl Study {
    pub fn record() -> Self {
        Self::default()
    }
}
pub fn active(a: &Agent<'_>, p: PlayerId, kind: usize) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m) if m.unified.is_some())
        || a.study.as_ref().is_some_and(|s| {
            s.request.is_none() || (s.request == Some((p.index(), kind)) && s.first.is_none())
        })
}
pub(crate) fn context(a: &Agent<'_>, g: &GameState, p: PlayerId) -> [f32; 16] {
    let mut x = [0.; 16];
    let me = p.index();
    for &id in &g.battlefield {
        if g.is_face_down(id) {
            continue;
        }
        let Some(o) = g.object(id) else { continue };
        let j = if g.controller_of(o) == p { 0 } else { 3 };
        if o.is_creature() {
            let pow = g.calculated_power(id).unwrap_or(0).max(0) as f32;
            if !g.is_tapped(id) {
                x[j] += pow / 4.;
            }
            x[j + 1] += g.calculated_toughness(id).unwrap_or(0).max(0) as f32 / 4.;
        } else if o.is_land() {
            x[j + 2] += 1.;
        }
    }
    for &id in &g.players[me].hand {
        if let Some(o) = g.object(id) {
            x[6] += u8::from(o.is_land()) as f32;
            x[7] += u8::from(payoff(o)) as f32;
            x[8] += cards::direct_damage(o).unwrap_or(0) as f32 / 3.;
            x[9] += u8::from(o.is_creature()) as f32;
        }
    }
    // Open lists, subtract visible cards only. Counts are priors, never
    // assertions about individual cards in the other player's hand.
    let q = me ^ 1;
    let unseen = a.lists.unseen(g, q);
    let mut total = 0.;
    for (name, _, f) in a.lists.profiles(q) {
        let copies = unseen.get(name).copied().unwrap_or(0) as f32;
        total += copies;
        for (i, k) in [
            "type.creature",
            "type.instant",
            "spell.DealDamageEffect.amount",
            "type.land",
        ]
        .iter()
        .enumerate()
        {
            if f.contains_key(*k) {
                x[10 + i] += copies;
            }
        }
    }
    if total > 0. {
        for v in &mut x[10..14] {
            *v /= total;
        }
    }
    x[14] = g.turn_store.turn_history.spells_cast_by_player(p) as f32;
    x[15] = g.turn.turn_number as f32 / 5.;
    x
}
pub fn select(
    a: &mut Agent<'_>,
    g: &GameState,
    p: PlayerId,
    kind: usize,
    rows: Vec<Row>,
    base: usize,
) -> usize {
    let ctx = context(a, g, p);
    let x = rows
        .into_iter()
        .map(|r| {
            let mut z = [0.; N];
            z[..32].copy_from_slice(&r);
            z[32..].copy_from_slice(&ctx);
            z.map(|v| v.clamp(-8., 8.))
        })
        .collect::<Vec<_>>();
    let mut pick = base;
    if let Seat::Network(m) = a.seats[p.index()]
        && let Some(h) = &m.unified
    {
        pick = h.rank(&x, kind, base);
        let key = if pick == base {
            "unified_keep"
        } else {
            ["unified_resource", "unified_defense", "unified_target"][kind]
        };
        *a.events[p.index()].entry(key).or_default() += 1;
    }
    if let Some(s) = a.study.as_mut() {
        if s.request.is_none() {
            if s.recorded.len() < 256 {
                s.recorded.push(json!({"x":x[pick].as_slice(),"p":p.index(),"turn":g.turn.turn_number,"kind":kind}));
            }
        } else if s.first.is_none() && s.request == Some((p.index(), kind)) {
            pick = s.force.unwrap_or(pick);
            s.first = Some(Menu {
                rows: x,
                pick,
                turn: g.turn.turn_number,
                life: g.players[p.index()].life,
                creatures: g
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&id| {
                        !g.is_face_down(id)
                            && g.object(id)
                                .is_some_and(|o| g.controller_of(o) == p && o.is_creature())
                    })
                    .collect(),
            });
        }
    }
    pick
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Zone, curriculum, interaction::Lists};
    #[test]
    fn priors_use_list_counts_but_ignore_hidden_zone_assignments() {
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let card = curriculum::creature("Threat", (1, 2)).prowess().build();
        let land = crate::finishers::tests::land("Mountain", crate::Subtype::Mountain);
        let deck = [card.clone(), land.clone()];
        let mut a = Agent::new([Seat::Teacher; 2], 1, false);
        a.lists = Lists::new([&deck, &deck]);
        let view = |swap: bool, reveal: bool| {
            let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
            let (hand, top) = if swap { (&card, &land) } else { (&land, &card) };
            g.create_object_from_definition(
                hand,
                q,
                if reveal { Zone::Graveyard } else { Zone::Hand },
            );
            g.create_object_from_definition(top, q, Zone::Library);
            context(&a, &g, p)
        };
        assert_eq!(view(true, false), view(false, false));
        assert_eq!(view(true, false)[10], 0.5);
        assert_eq!(view(true, true)[10], 0.);
        assert_eq!(view(false, true)[10], 1.);
    }
    #[test]
    fn rejects_corrupt_strategic_parameters() {
        let zero = |n: usize, m: usize| json!({"w":vec![vec![0.;n];m],"b":vec![0.;m]});
        let mut v = json!({"schema":"ironsmith-unified-v1","first":zero(N,64),"second":zero(64,32),"output":zero(32,5),"margins":[1,1,1],"checks":vec![(vec![0.;N],[0.,0.5,0.,0.5,0.5]);3]});
        assert!(Head::parse(&v).is_ok());
        v["checks"][1][1][3] = json!(0.8);
        assert!(Head::parse(&v).is_err());
        v["first"] = zero(20, 64);
        assert!(Head::parse(&v).is_err());
    }
}
