//! Player-relative input. The network never receives names, object ids,
//! shuffle seeds, library order, or the other seat's private cards.
use crate::{
    GameState, advanced, cards,
    interaction::{Lists, mana_up},
};
use ironsmith::{ObjectId, game_state::Target};
use serde_json::{Value, json};

pub const WIDTH: usize = 64;
pub struct Position {
    pub global: Vec<f32>,
    pub tokens: Vec<Vec<f32>>,
}
pub fn encode(f: &cards::Features) -> Vec<f32> {
    let mut x = vec![0.; WIDTH];
    for (i, k) in [
        "mana_value",
        "power",
        "toughness",
        "type.creature",
        "type.land",
        "type.instant",
        "type.sorcery",
        "type.artifact",
        "type.enchantment",
        "type.planeswalker",
    ]
    .iter()
    .enumerate()
    {
        x[16 + i] = f.get(*k).copied().unwrap_or_default() / if i < 3 { 6. } else { 1. };
    }
    for (k, v) in f {
        let hash = k
            .bytes()
            .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
        x[26 + hash as usize % 38] += v.clamp(-4., 4.) * if hash >> 31 == 0 { 0.25 } else { -0.25 };
    }
    x
}
impl Position {
    pub fn read(g: &GameState, lists: &Lists) -> Option<Self> {
        let actor = g.turn.active_player.index();
        let other = actor ^ 1;
        let mut tokens = vec![];
        let mana = mana_up(g, actor);
        let mut card = |id: ObjectId, zone: usize| -> Option<()> {
            if g.is_face_down(id) {
                return None;
            }
            let o = g.object(id)?;
            let mut x = encode(&cards::features(o));
            x[zone] = 1.;
            x[6] = if (if zone == 0 {
                g.controller_of(o)
            } else {
                o.owner
            })
            .index()
                == actor
            {
                1.
            } else {
                -1.
            };
            x[7] = g.is_tapped(id) as u8 as f32;
            x[8] = o.attachments.len() as f32;
            x[9] = o.attached_to.is_some() as u8 as f32;
            x[10] = g.damage_on(id) as f32 / 6.;
            x[11] = g
                .stack
                .iter()
                .any(|s| s.targets.contains(&Target::Object(id))) as u8 as f32;
            x[12] = (zone == 1
                && o.mana_cost
                    .as_ref()
                    .is_some_and(|c| c.mana_value() as usize <= mana)) as u8
                as f32;
            x[13] = o.power().unwrap_or_default() as f32 / 6.;
            x[14] = o.toughness().unwrap_or_default() as f32 / 6.;
            tokens.push(x);
            Some(())
        };
        for &id in &g.battlefield {
            card(id, 0)?;
        }
        for &id in &g.players[actor].hand {
            card(id, 1)?;
        }
        for p in &g.players {
            for &id in p.graveyard.iter().rev().take(8) {
                card(id, 2)?;
            }
        }
        for &id in g.exile.iter().rev().take(8) {
            card(id, 3)?;
        }
        for &id in &g.command_zone {
            card(id, 4)?;
        }
        for s in &g.stack {
            card(s.object_id, 5)?;
        }
        if tokens.len() > 94 {
            return None;
        }
        for seat in [actor, other] {
            let mut deck = vec![0.; WIDTH];
            let size = lists.starting()[seat].values().sum::<usize>().max(1);
            for (_, n, f) in lists.profiles(seat) {
                for (v, amount) in deck.iter_mut().zip(encode(f)) {
                    *v += amount * n as f32 / size as f32;
                }
            }
            deck[6] = if seat == actor { 1. } else { -1. };
            deck[15] = 1.;
            tokens.push(deck);
        }
        let mut global = advanced::board(g);
        global.extend([
            mana as f32 / 6.,
            mana_up(g, other) as f32 / 6.,
            g.turn.turn_number as f32 / 20.,
            g.stack.len() as f32 / 4.,
        ]);
        for x in global.iter_mut().chain(tokens.iter_mut().flatten()) {
            *x = x.clamp(-6., 6.);
        }
        Some(Self { global, tokens })
    }
    pub fn row(&self) -> Value {
        json!([self.global, self.tokens])
    }
}

type Layer = (Vec<Vec<f32>>, Vec<f32>);
fn apply((weights, bias): &Layer, x: &[f32]) -> Vec<f32> {
    weights
        .iter()
        .zip(bias)
        .map(|(row, b)| row.iter().zip(x).fold(*b, |acc, (w, x)| acc + w * x))
        .collect()
}
fn relu(mut x: Vec<f32>) -> Vec<f32> {
    for v in &mut x {
        *v = v.max(0.);
    }
    x
}
fn layers(data: &Value, sizes: &[(usize, usize)]) -> Result<Vec<Layer>, String> {
    let layers: Vec<Layer> = serde_json::from_value(data.clone()).map_err(|e| e.to_string())?;
    if layers.len() != sizes.len()
        || layers.iter().zip(sizes).any(|((w, b), &(i, o))| {
            w.len() != o
                || b.len() != o
                || w.iter().any(|r| r.len() != i)
                || w.iter()
                    .flatten()
                    .chain(b)
                    .any(|x| !x.is_finite() || x.abs() > 100.)
        })
    {
        return Err("invalid planner weights".into());
    }
    Ok(layers)
}
// v2 keeps the same player-relative tokens, public features and policy prior.
// Width 32, four eight-dimensional heads, two pre-normalized residual blocks.
enum Evaluator {
    Single(Vec<Layer>),
    Transformer(Vec<Layer>),
}

fn normalize(x: &[f32]) -> Vec<f32> {
    let mean = x.iter().sum::<f32>() / x.len() as f32;
    let variance = x.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / x.len() as f32;
    let scale = (variance + 1e-5).sqrt().recip();
    x.iter().map(|v| (v - mean) * scale).collect()
}

fn attention_block(states: &mut [Vec<f32>], layers: &[Layer]) {
    // Freeze every key and value before updating any token.
    let qkv: Vec<_> = states
        .iter()
        .map(|x| apply(&layers[0], &normalize(x)))
        .collect();
    let mut weights = vec![0.; states.len()];
    for (state, query) in states.iter_mut().zip(&qkv) {
        let mut ctx = [0.; 32];
        for start in (0..32).step_by(8) {
            let q = &query[start..start + 8];
            for (w, src) in weights.iter_mut().zip(&qkv) {
                *w = q
                    .iter()
                    .zip(&src[32 + start..40 + start])
                    .map(|(a, b)| a * b)
                    .sum::<f32>()
                    / 8_f32.sqrt();
            }
            let max = weights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            for w in &mut weights {
                *w = (*w - max).exp();
            }
            let sum = weights.iter().sum::<f32>();
            for (w, src) in weights.iter().zip(&qkv) {
                for (v, k) in ctx[start..start + 8]
                    .iter_mut()
                    .zip(&src[64 + start..72 + start])
                {
                    *v += k * (w / sum);
                }
            }
        }
        for (v, d) in state.iter_mut().zip(apply(&layers[1], &ctx)) {
            *v += d;
        }
        let ff = relu(apply(&layers[2], &normalize(state)));
        for (v, d) in state.iter_mut().zip(apply(&layers[3], &ff)) {
            *v += d;
        }
    }
}

fn representation(layers: &[Layer], pos: &Position) -> Vec<f32> {
    let mut states: Vec<_> = pos.tokens.iter().map(|t| apply(&layers[0], t)).collect();
    for block in layers[1..9].chunks_exact(4) {
        attention_block(&mut states, block);
    }
    let mut x = pos.global.clone();
    x.resize(80, 0.);
    for state in &states {
        for (v, d) in x[48..].iter_mut().zip(normalize(state)) {
            *v += d / states.len() as f32;
        }
    }
    relu(apply(&layers[9], &x))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Allocation {
    Standard,
    Selective,
    Compare,
    Filter,
    Aim,
    Variable,
}
struct Joint {
    allocation: Allocation,
    heads: Vec<Layer>,
    blend: f32,
}

pub struct Guidance {
    pub policy: Vec<f32>,
    pub q: Vec<f32>,
    pub blend: f32,
}

impl Joint {
    // All legal alternatives use one pooled state. No action index or
    // teacher visits are input features. Q predicts a residual in logit space.
    fn predict(
        &self,
        backbone: &[Layer],
        pos: &Position,
        rows: &[Vec<f32>],
    ) -> (Guidance, Vec<f32>, f32) {
        let state = representation(backbone, pos);
        let v = apply(&backbone[10], &state)[0];
        let mut policy = Vec::with_capacity(rows.len());
        let mut q = Vec::with_capacity(rows.len());
        for row in rows {
            let a: Vec<_> = apply(&self.heads[0], &row[..92])
                .into_iter()
                .map(f32::tanh)
                .collect();
            let mut x = state.clone();
            x.extend_from_slice(&a);
            x.extend(a.iter().zip(&state).map(|(a, h)| a * h));
            let f = relu(apply(&self.heads[1], &x));
            policy.push(apply(&self.heads[2], &f)[0]);
            q.push(v + apply(&self.heads[3], &f)[0]);
        }
        (
            Guidance {
                policy,
                q,
                blend: self.blend,
            },
            apply(&self.heads[4], &state),
            v,
        )
    }
}

pub struct Network {
    pub version: u64,
    pub simulations: usize,
    pub retention: [f32; 6],
    value: Evaluator,
    student: Vec<Layer>,
    joint: Option<Joint>,
}
impl Network {
    pub fn parse(data: &Value) -> Result<Self, String> {
        let version = data["version"]
            .as_u64()
            .filter(|v| (19..=24).contains(v))
            .ok_or("invalid roadmap version")?;
        let simulations = data["simulations"]
            .as_u64()
            .filter(|n| *n <= 1024)
            .ok_or("invalid simulation budget")? as usize;
        if simulations == 0 && version < 23 {
            return Err("invalid planner configuration".into());
        }
        let direct = match data.get("direct") {
            None => false,
            Some(v)
                if v == "agreement-v1"
                    && data["schema"] == "ironsmith-planner-v3"
                    && data["allocation"] == "variable-v2"
                    && simulations == 0 =>
            {
                true
            }
            _ => return Err("invalid direct policy configuration".into()),
        };
        let retention: [f32; 6] =
            serde_json::from_value(data["retention"].clone()).map_err(|e| e.to_string())?;
        if retention.iter().any(|r| !(0.25..=4.).contains(r)) {
            return Err("invalid retention".into());
        }
        let net = Self {
            retention,
            version,
            simulations,
            value: match data["schema"].as_str() {
                Some("ironsmith-planner-v1") => Evaluator::Single(layers(
                    &data["value"],
                    &[(64, 16), (16, 48), (16, 16), (64, 16), (16, 1)],
                )?),
                Some("ironsmith-planner-v2" | "ironsmith-planner-v3")
                    if version == 24 && (simulations > 0 || direct) =>
                {
                    Evaluator::Transformer(layers(
                        &data["value"],
                        &[
                            (64, 32),
                            (32, 96),
                            (32, 32),
                            (32, 64),
                            (64, 32),
                            (32, 96),
                            (32, 32),
                            (32, 64),
                            (64, 32),
                            (80, 32),
                            (32, 1),
                        ],
                    )?)
                }
                _ => return Err("invalid planner architecture or search budget".into()),
            },
            joint: if data["schema"] == "ironsmith-planner-v3" {
                let blend = data["blend"]
                    .as_f64()
                    .filter(|x| (0.0..=1.0).contains(x))
                    .ok_or("invalid joint blend")? as f32;
                let allocation = match data.get("allocation") {
                    None => Allocation::Standard,
                    Some(s) if s == "spells-v1" => Allocation::Selective,
                    Some(s) if s == "compare-v1" => Allocation::Compare,
                    Some(s) if s == "filter-v1" => Allocation::Filter,
                    Some(s) if s == "aim-v1" => Allocation::Aim,
                    Some(s) if s == "variable-v2" => Allocation::Variable,
                    _ => return Err("invalid joint allocation".into()),
                };
                Some(Joint {
                    allocation,
                    blend,
                    heads: layers(
                        &data["joint"],
                        &[(92, 32), (96, 32), (32, 1), (32, 1), (32, 4)],
                    )?,
                })
            } else {
                None
            },
            student: if version >= 23 {
                layers(&data["student"], &[(160, 24), (24, 1)])?
            } else {
                vec![]
            },
        };
        type Check = ((Vec<f32>, Vec<Vec<f32>>), f32);
        let checks: Vec<Check> =
            serde_json::from_value(data["checks"].clone()).map_err(|e| e.to_string())?;
        let valid = |x: f32, y: f32| {
            x.is_finite() && y.is_finite() && (x - y).abs() < 1e-4 * (1. + y.abs())
        };
        if checks.is_empty()
            || checks.into_iter().any(|((global, tokens), y)| {
                global.len() != 48
                    || !(2..=96).contains(&tokens.len())
                    || tokens.iter().any(|x| x.len() != WIDTH)
                    || !valid(net.logit(&Position { global, tokens }), y)
            })
        {
            return Err("planner value parity failure".into());
        }
        if version >= 23 {
            let (row, y): (Vec<f32>, f32) =
                serde_json::from_value(data["student_check"].clone()).map_err(|e| e.to_string())?;
            if row.len() != 160 || !valid(net.prior(&row), y) {
                return Err("planner policy parity failure".into());
            }
        }
        if let (Some(joint), Evaluator::Transformer(backbone)) = (&net.joint, &net.value) {
            type JointCheck = (
                (Vec<f32>, Vec<Vec<f32>>),
                Vec<Vec<f32>>,
                Vec<f32>,
                Vec<f32>,
                [f32; 4],
            );
            let tests: Vec<JointCheck> =
                serde_json::from_value(data["joint_checks"].clone()).map_err(|e| e.to_string())?;
            if tests.is_empty() {
                return Err("missing joint checks".into());
            }
            for ((global, tokens), rows, policy, q, aux) in tests {
                if global.len() != 48
                    || !(2..=96).contains(&tokens.len())
                    || tokens.iter().any(|r| r.len() != WIDTH)
                    || !(2..=4).contains(&rows.len())
                    || rows.iter().any(|r| r.len() != 92)
                    || policy.len() != rows.len()
                    || q.len() != rows.len()
                {
                    return Err("invalid joint check".into());
                }
                let (pred, extra, _) = joint.predict(backbone, &Position { global, tokens }, &rows);
                if pred
                    .policy
                    .into_iter()
                    .chain(pred.q)
                    .chain(extra)
                    .zip(policy.into_iter().chain(q).chain(aux))
                    .any(|(x, y)| !valid(x, y))
                {
                    return Err("joint planner parity failure".into());
                }
            }
        }
        Ok(net)
    }
    pub fn allocation(&self) -> Allocation {
        self.joint
            .as_ref()
            .map_or(Allocation::Standard, |j| j.allocation)
    }
    pub fn guidance(&self, pos: &Position, rows: &[Vec<f32>]) -> Option<Guidance> {
        self.guidance_with_value(pos, rows).map(|(heads, _)| heads)
    }
    pub fn guidance_with_value(
        &self,
        pos: &Position,
        rows: &[Vec<f32>],
    ) -> Option<(Guidance, f32)> {
        let Evaluator::Transformer(backbone) = &self.value else {
            return None;
        };
        let joint = self.joint.as_ref()?;
        if rows.iter().any(|r| r.len() != 160) {
            return None;
        }
        let (mut pred, _, v) = joint.predict(backbone, pos, rows);
        for q in &mut pred.q {
            *q = 1. / (1. + (-*q).exp())
        }
        Some((pred, 1. / (1. + (-v).exp())))
    }
    pub fn prior(&self, x: &[f32]) -> f32 {
        if self.student.is_empty() {
            return 0.;
        }
        apply(&self.student[1], &relu(apply(&self.student[0], x)))[0]
    }
    pub fn logit(&self, pos: &Position) -> f32 {
        let layers = match &self.value {
            Evaluator::Single(layers) => layers,
            Evaluator::Transformer(layers) => {
                return apply(&layers[10], &representation(layers, pos))[0];
            }
        };
        let h: Vec<_> = pos
            .tokens
            .iter()
            .map(|t| relu(apply(&layers[0], t)))
            .collect();
        let qkv: Vec<_> = h.iter().map(|t| apply(&layers[1], t)).collect();
        let mut x = pos.global.clone();
        x.resize(64, 0.);
        for (row, t) in qkv.iter().zip(&h) {
            let mut w: Vec<_> = qkv
                .iter()
                .map(|src| {
                    row[..16]
                        .iter()
                        .zip(&src[16..32])
                        .map(|(q, k)| q * k)
                        .sum::<f32>()
                        / 4.
                })
                .collect();
            let max = w.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            for z in &mut w {
                *z = (*z - max).exp();
            }
            let sum = w.iter().sum::<f32>();
            let mut ctx = [0.; 16];
            for (src, weight) in qkv.iter().zip(w) {
                for (v, k) in ctx.iter_mut().zip(&src[32..]) {
                    *v += k * weight / sum;
                }
            }
            for (i, v) in apply(&layers[2], &ctx).iter().enumerate() {
                x[48 + i] += (v + t[i]).max(0.) / h.len() as f32;
            }
        }
        apply(&layers[4], &relu(apply(&layers[3], &x)))[0]
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    #[test]
    fn explicit_type_channels_match_compiled_feature_names() {
        let deck = crate::deck(true);
        let list = Lists::new([&deck, &deck]);
        let mut land = false;
        let mut creature = false;
        for (_, _, f) in list.profiles(0) {
            let t = encode(f);
            land |= t[20] == 1.;
            creature |= t[19] == 1.;
        }
        assert!(land && creature);
    }

    #[test]
    fn observations_are_invariant_to_unknown_zones() {
        let decks = [crate::deck(false), crate::deck(true)];
        let (g, lists) = crate::deal_format(4, &decks, "modern");
        let seat = g.turn.active_player.index();
        let defs = decks.iter().flatten().map(|d| (d.name(), d)).collect();
        let sampled =
            crate::coach::sample_with_belief(&g, &lists, &defs, seat, crate::Rng(84), 2.).unwrap();
        let read = |g| Position::read(g, &lists).unwrap().row();
        assert_eq!(read(&g), read(&sampled));
        let mut altered = sampled.clone();
        altered.draw_cards(g.turn.active_player, 1);
        assert_ne!(read(&g), read(&altered));
    }
    #[test]
    fn attention_reads_all_four_heads_without_token_order_dependence() {
        let layer = |i, j| (vec![vec![0.; i]; j], vec![0.; j]);
        let mut b = [layer(32, 96), layer(32, 32), layer(32, 64), layer(64, 32)];
        for i in 0..32 {
            b[0].0[i + 64][i] = 1.;
            b[1].0[i][i] = 1.;
        }
        let mut states = vec![vec![0.; 32], vec![0.; 32]];
        for i in [0, 9, 18, 27] {
            states[1][i] = 1.;
        }
        let mut other = states.clone();
        other.reverse();
        attention_block(&mut states, &b);
        attention_block(&mut other, &b);
        other.reverse();
        assert_eq!(states, other);
        for i in [0, 9, 18, 27] {
            assert!(states[0][i] > 1.);
        }
        assert!(states[0][31] < 0.);
    }

    pub(crate) fn joint_fixture() -> Value {
        let patch: Value = serde_json::from_slice(include_bytes!(
            "../../../ironsmith-duel-ai/duel-v95-search.json"
        ))
        .unwrap();
        let mut model: Value = serde_json::from_slice(include_bytes!(
            "../../../ironsmith-duel-ai/duel-v24-planner.json"
        ))
        .unwrap();
        let data = &mut model;
        for k in ["checks", "value", "simulations"] {
            data[k] = patch[k].clone();
        }
        let layer = |a, b| json!([vec![vec![0_f32; a]; b], vec![0_f32; b]]);
        let obs = data["checks"][0][0].clone();
        let v = data["checks"][0][1].clone();
        data["schema"] = json!("ironsmith-planner-v3");
        data["blend"] = json!(0.35);
        data["joint"] = json!([
            layer(92, 32),
            layer(96, 32),
            layer(32, 1),
            layer(32, 1),
            layer(32, 4)
        ]);
        data["joint_checks"] = json!([[
            obs,
            vec![vec![0_f32; 92]; 2],
            [0., 0.],
            [v, v],
            [0., 0., 0., 0.]
        ]]);
        model
    }
    #[test]
    fn joint_checks_cover_policy_q_and_future_heads() {
        let data = &mut joint_fixture();
        assert!(Network::parse(data).is_ok());
        for i in 2..=4 {
            let mut bad = data.clone();
            bad["joint_checks"][0][i][0] = json!(999.);
            assert!(Network::parse(&bad).is_err());
        }
        data["joint_checks"][0][1][0] = json!([]);
        assert!(Network::parse(data).is_err());
    }

    #[test]
    fn direct_execution_only_accepts_a_checked_joint_model_with_zero_rollouts() {
        let mut data = joint_fixture();
        data["simulations"] = json!(0);
        assert!(Network::parse(&data).is_err());
        data["direct"] = json!("agreement-v1");
        assert!(Network::parse(&data).is_err());
        data["allocation"] = json!("variable-v2");
        assert!(Network::parse(&data).is_ok());
        data["simulations"] = json!(4);
        assert!(Network::parse(&data).is_err());
        data["simulations"] = json!(0);
        data["joint_checks"][0][3][0] = json!(123.);
        assert!(Network::parse(&data).is_err());
    }

    #[test]
    fn rejects_corrupt_weights() {
        assert!(layers(&json!([[[[0.]], [0.]]]), &[(2, 1)]).is_err());
        assert!(layers(&json!([[[[1e20]], [0.]]]), &[(1, 1)]).is_err());
        assert!(Network::parse(&json!({"version":24,"simulations":65536})).is_err());
    }
}
