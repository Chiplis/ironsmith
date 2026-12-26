//! CPU inference for the frozen guide-long ensemble. See jepa_export_guide.py,
//! jepa_position.positions and jepa_race.race for the training-side layout.
use crate::{CardType, GameState, PlayerId};
use ironsmith::{ObjectId, object::CounterType};
use ironsmith_core::StaticAbilityId as K;
use std::{collections::BTreeMap, sync::OnceLock};

const POSITION: usize = 119;
const RACE: usize = 224;

struct Head {
    width: usize,
    params: Vec<f32>,
}

fn linear<const N: usize>(params: &mut &[f32], x: &[f32]) -> [f32; N] {
    let (weights, rest) = params.split_at(x.len() * N);
    let (bias, rest) = rest.split_at(N);
    *params = rest;
    let mut y = [0.; N];
    for (i, row) in weights.chunks_exact(x.len()).enumerate() {
        y[i] = row.iter().zip(x).fold(bias[i], |sum, (w, v)| sum + w * v);
    }
    y
}

impl Head {
    fn load(input: &mut &[u8], width: usize) -> Result<Self, String> {
        let n = 64 * (width + 1) + 32 * 65 + 2 * 32 + 33;
        let (bytes, rest) = input
            .split_at_checked((n + 2) * 4)
            .ok_or("truncated guide")?;
        *input = rest;
        let mut params: Vec<_> = bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let expected = params.split_off(n);
        let head = Self { width, params };
        for (probe, reference) in expected.into_iter().enumerate() {
            let x = std::array::from_fn(|i| {
                if probe == 0 {
                    0.
                } else {
                    ((i % 17) as f32 - 7.) / 8.
                }
            });
            let score = head.score(&x);
            if !score.is_finite() || (score - reference).abs() > 1e-5 {
                return Err("guide score differs from PyTorch".into());
            }
        }
        Ok(head)
    }

    fn score(&self, x: &[f32; RACE]) -> f32 {
        let mut p = self.params.as_slice();
        let h = linear::<64>(&mut p, &x[..self.width]).map(|v| v / (1. + (-v).exp()));
        let mut z = linear::<32>(&mut p, &h);
        let mean = z.iter().sum::<f32>() / 32.;
        let var = z.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / 32.;
        let scale = (var + 1e-5).sqrt().recip();
        for (i, v) in z.iter_mut().enumerate() {
            *v = (*v - mean) * scale * p[i] + p[i + 32];
        }
        p = &p[64..];
        let [logit] = linear(&mut p, &z);
        1. / (1. + (-logit).exp())
    }
}

/// Contextual combination of the position, race and card models.
/// Training and the feature order are in train_blend.py.
pub(super) struct Blend {
    weights: [[f32; 3]; 7],
}

impl Blend {
    pub(super) fn from_file(path: &str) -> Result<&'static Self, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let mut data: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let blend = Self {
            weights: serde_json::from_value(data["weights"].take()).map_err(|e| e.to_string())?,
        };
        if data["schema"] != "search-blend-v1"
            || blend.weights.iter().flatten().any(|v| !v.is_finite() || v.abs() > 5.)
        {
            return Err("invalid search blend".into());
        }
        Ok(Box::leak(Box::new(blend)))
    }

    fn score(&self, x: &[f32; RACE], probabilities: [f32; 3]) -> Option<f32> {
        let gates = [
            1.,
            (1. - 2. * x[110]).clamp(0., 1.),
            (x[110] - 0.5).clamp(0., 1.),
            (x[14] + x[48]).min(1.),
            (1. - 2. * x[0].min(x[34])).clamp(0., 1.),
            (1. - 2. * x[8].min(x[42])).clamp(0., 1.),
            (0.5 * (x[5] + x[39])).min(1.),
        ];
        let logits = probabilities.map(|p| {
            let p = p.clamp(0.001, 0.999);
            (p / (1. - p)).ln()
        });
        let mut z = 0.;
        for (gate, row) in gates.into_iter().zip(self.weights) {
            for (weight, value) in row.into_iter().zip(logits) {
                z += gate * weight * value;
            }
        }
        z.is_finite().then(|| 1. / (1. + (-z).exp()))
    }
}

pub(super) struct Value {
    joint: bool,
    heads: Vec<Head>,
    roles: BTreeMap<String, u16>,
}

impl Value {
    pub(super) fn get() -> Result<&'static Self, String> {
        static MODEL: OnceLock<Result<Value, String>> = OnceLock::new();
        MODEL
            .get_or_init(|| Self::parse(crate::GUIDE_WEIGHTS))
            .as_ref()
            .map_err(Clone::clone)
    }

    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let (joint, mut input) = if let Some(rest) = bytes.strip_prefix(b"ISWORLD1") {
            (true, rest)
        } else {
            (false, bytes.strip_prefix(b"ISGUIDE1").ok_or("wrong guide format")?)
        };
        let mut heads = Vec::new();
        for width in [POSITION, POSITION, POSITION, POSITION, RACE, RACE, RACE] {
            heads.push(Head::load(&mut input, width)?);
        }
        let roles = serde_json::from_slice(input).map_err(|e| e.to_string())?;
        Ok(Self { joint, heads, roles })
    }

    /// A refitted value file for offline comparisons; lives for the process.
    #[allow(dead_code)] // Native arena only.
    pub(super) fn from_file(path: &str) -> Result<&'static Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        Ok(Box::leak(Box::new(Self::parse(&bytes)?)))
    }

    /// Call only inside playouts after coach::sample_visible replaced unknown cards.
    pub(super) fn score_sample(&self, g: &GameState, seat: PlayerId) -> Option<f32> {
        let mut own = self.features(g, seat)?;
        if !self.joint {
            return self.predict(&own);
        }
        let mut other = self.features(g, g.players[seat.index() ^ 1].id)?;
        // train_world_value.joint replaces the redundant board differences.
        own[68..76].copy_from_slice(&other[102..110]);
        own[76..81].copy_from_slice(&other[197..202]);
        own[81..102].copy_from_slice(&other[203..224]);
        other[68..76].copy_from_slice(&own[102..110]);
        other[76..81].copy_from_slice(&own[197..202]);
        other[81..102].copy_from_slice(&own[203..224]);
        Some((self.predict(&own)? + 1. - self.predict(&other)?) * 0.5)
    }

    // Price threats that can connect through the available blockers. Use
    // only the same public features as the learned position evaluator.
    pub(super) fn pressure(&self, g: &GameState, seat: PlayerId) -> Option<f32> {
        let x = self.features(g, seat)?;
        let [position, race] = self.parts(&x);
        let score = |i: usize| {
            let side = &x[34 * i..];
            let other = &x[34 * (1 - i)..];
            let damage = x[POSITION + 26 * i + 11] * 5.;
            let clock = (damage / (other[0] * 20.).max(1.)).min(1.);
            0.30 * side[5] + 0.22 * side[9] + 0.15 * side[13] + 0.12 * side[14]
                + 0.10 * side[19] + 0.12 * side[20] + 0.16 * side[23] + 0.48 * clock
                + 0.19 * side[1] + 0.06 * side[7]
        };
        let material = (0.5 + score(0) - score(1)).clamp(0.01, 0.99);
        Some(0.35 * position + 0.30 * race + 0.35 * material)
    }

    pub(super) fn contextual(
        &self,
        g: &GameState,
        seat: PlayerId,
        cards: f32,
        blend: &Blend,
    ) -> Option<f32> {
        let x = self.features(g, seat)?;
        let [position, race] = self.parts(&x);
        blend.score(&x, [position, race, cards])
    }

    fn parts(&self, x: &[f32; RACE]) -> [f32; 2] {
        let average =
            |heads: &[Head]| heads.iter().map(|h| h.score(x)).sum::<f32>() / heads.len() as f32;
        [average(&self.heads[..4]), average(&self.heads[4..])]
    }

    fn predict(&self, x: &[f32; RACE]) -> Option<f32> {
        let [position, race] = self.parts(x);
        let score = 0.65 * position + 0.35 * race;
        score.is_finite().then_some(score)
    }

    // Only public battlefield objects and this seat's own hand contribute
    // card features. The other player's hand and both libraries supply counts.
    pub(super) fn features(&self, g: &GameState, seat: PlayerId) -> Option<[f32; RACE]> {
        let mut field: [Vec<Card>; 2] = Default::default();
        for &id in &g.battlefield {
            if g.is_face_down(id) {
                return None;
            }
            let owner = g.controller_of(g.object(id)?);
            field[usize::from(owner != seat)].push(self.card(g, id, true)?);
        }
        let hand = g.players[seat.index()]
            .hand
            .iter()
            .map(|&id| self.card(g, id, false))
            .collect::<Option<Vec<_>>>()?;
        let mut position = [[0.; 34]; 2];
        let mut race = [[0.; 26]; 2];
        for i in 0..2 {
            let player = &g.players[seat.index() ^ i];
            let active = g.turn.active_player == player.id;
            let life = player.life as f32;
            let p = &mut position[i];
            p[..8].copy_from_slice(&[
                life.clamp(0., 32.) / 20.,
                life.min(8.) / 8.,
                player.poison_counters as f32 / 8.,
                player.energy_counters as f32 / 8.,
                flag(active),
                player.hand.len() as f32 / 6.,
                player.library.len() as f32 / 64.,
                flag(g.monarch() == Some(player.id)),
            ]);
            let r = &mut race[i];
            let blockers: Vec<_> = field[1 - i]
                .iter()
                .filter(|c| c.body && (active || c.ready))
                .collect();
            let catch = blockers.iter().filter(|c| c.flying || c.reach).count();
            let biggest = blockers.iter().map(|c| c.tough).fold(0., f32::max);
            let mut army = Vec::new();
            let mut air = Vec::new();
            for c in &field[i] {
                p[8] += flag(c.land);
                p[10] += flag(c.land && c.ready) / 5.;
                if !c.land && !c.body {
                    p[11] += 1. / 5.;
                    p[12] += c.cost.min(10.) / 10.;
                    r[14] += 1.;
                }
                if c.body {
                    let a = c.power;
                    army.push(a);
                    if c.flying {
                        air.push(a);
                    }
                    p[13] += 1. / 5.;
                    p[14] += a / 10.;
                    p[15] += c.remaining / 10.;
                    p[16] += c.cost.min(10.) / 10.;
                    p[17] += flag(c.ready) / 4.;
                    p[18] += flag(c.ready) * a / 10.;
                    p[19] += flag(c.flying || c.menace) * a / 8.;
                    p[20] += flag(c.lifelink) * a / 8.;
                    p[21] = p[21].max(a / 6.);
                    p[22] = p[22].max(c.remaining / 6.);
                    p[29] += flag(c.touch) / 3.;
                    p[30] += flag(c.trample) * a / 10.;
                    p[31] += (flag(c.first) + flag(c.indestructible)) / 3.;
                    r[usize::from(!c.ready)] += 1.;
                    r[2] += flag(c.flying);
                    r[3] += flag(c.touch);
                    r[4] += flag(c.first);
                    r[5] += flag(c.vigilance) * a;
                    r[6] += flag(c.lifelink) * a;
                    r[7] += a;
                    r[8] += c.tough;
                    if a > biggest {
                        r[9] += 1.;
                        r[10] += a;
                    }
                }
                p[23] += c.loyalty / 8.;
                p[24] += c.plus / 8.;
                p[25] += c.other / 8.;
                p[26] += flag(c.enchantment) / 4.;
                p[27] += flag(c.artifact) / 4.;
                p[28] += flag(c.walker) / 3.;
                p[32] += flag(c.token) / 4.;
                p[33] += flag(!c.land && !c.ready) / 4.;
                if c.land {
                    r[12] += 1.;
                } else {
                    r[13] += 1.;
                    r[15] += flag(c.cost >= 3.);
                    c.roles(&mut r[16..]);
                }
            }
            p[9] = p[8].min(3.) / 3.;
            p[8] /= 6.;
            r[11] = excess(air, catch).max(excess(army, blockers.len()));
            for v in &mut r[..16] {
                *v /= 5.;
            }
        }
        let mut x = [0.; RACE];
        sides(&mut x[..102], &position);
        let supply =
            field[0].iter().filter(|c| c.land).count() as f32 + flag(hand.iter().any(|c| c.land));
        for c in hand {
            let cheap = !c.land && c.cost.min(10.) <= supply;
            x[102] += flag(c.land) / 4.;
            x[103] += flag(!c.land) / 4.;
            x[104] += flag(c.body) / 4.;
            x[105] += flag(cheap) / 4.;
            x[106] += flag(cheap && c.body) / 4.;
            x[107] += c.cost.min(10.) / 16.;
            x[108] += flag(c.instant) / 4.;
            x[109] += flag(c.sorcery) / 4.;
            if c.land {
                x[202] += flag(supply > 4.) / 4.;
            } else {
                let cheap = c.cost <= supply;
                x[197] += flag(cheap) / 4.;
                x[198] += flag(cheap && c.body) / 4.;
                x[199] += flag(c.body) * c.power / 4.;
                x[200] += flag(c.cost > supply + 1.) / 4.;
                x[201] += flag(c.cost == supply + 1.) / 4.;
                x[203] += flag(c.cost <= 2.) / 4.;
                c.roles(&mut x[204..214]);
                if cheap {
                    c.roles(&mut x[214..]);
                }
            }
        }
        x[110] = g.turn.turn_number as f32 / 16.;
        for i in 0..2 {
            let (a, b) = (&position[i], &position[1 - i]);
            let (damage, need) = (a[14] * 10., b[0] * 20.);
            x[111 + 4 * i..115 + 4 * i].copy_from_slice(&[
                (damage - need).clamp(-8., 8.) / 8.,
                flag(damage >= need),
                (a[13] - b[17] * 0.8).max(0.),
                damage / need.max(4.),
            ]);
        }
        sides(&mut x[POSITION..197], &race);
        Some(x.map(|v| v.clamp(-4., 4.)))
    }

    fn card(&self, g: &GameState, id: ObjectId, field: bool) -> Option<Card> {
        let o = g.object(id)?;
        let has = |k| o.has_static_ability_id(k);
        let is = |t| o.card_types.contains(&t);
        let count = |k| o.counters.get(&k).copied().unwrap_or(0) as f32;
        let (p, t) = if field {
            (g.calculated_power(id), g.calculated_toughness(id))
        } else {
            (o.power(), o.toughness())
        };
        let t = t.unwrap_or(0) as f32;
        Some(Card {
            body: is(CardType::Creature),
            land: is(CardType::Land),
            instant: is(CardType::Instant),
            sorcery: is(CardType::Sorcery),
            enchantment: is(CardType::Enchantment),
            walker: is(CardType::Planeswalker),
            artifact: is(CardType::Artifact),
            ready: !g.is_tapped(id),
            token: o.token_creation_method.is_some(),
            power: (p.unwrap_or(0) as f32).clamp(0., 16.)
                * (1. + flag(has(K::DoubleStrike)))
                * flag(!has(K::Defender)),
            tough: t.clamp(0., 16.),
            remaining: (t - g.damage_on(id) as f32).clamp(0., 16.),
            cost: o
                .mana_cost
                .as_ref()
                .map_or(0., |v| v.mana_value() as f32)
                .min(15.),
            flying: has(K::Flying),
            menace: has(K::Menace),
            reach: has(K::Reach),
            touch: has(K::Deathtouch),
            first: has(K::FirstStrike),
            vigilance: has(K::Vigilance),
            lifelink: has(K::Lifelink),
            trample: has(K::Trample),
            indestructible: has(K::Indestructible),
            loyalty: count(CounterType::Loyalty),
            plus: count(CounterType::PlusOnePlusOne),
            other: count(CounterType::Charge) + count(CounterType::Shield),
            roles: self.roles.get(o.name.as_str()).copied().unwrap_or_default(),
        })
    }
}

fn flag(v: bool) -> f32 {
    u8::from(v) as f32
}
fn sides<const N: usize>(out: &mut [f32], pair: &[[f32; N]; 2]) {
    out[..N].copy_from_slice(&pair[0]);
    out[N..2 * N].copy_from_slice(&pair[1]);
    for i in 0..N {
        out[2 * N + i] = pair[0][i] - pair[1][i];
    }
}
fn excess(mut power: Vec<f32>, blockers: usize) -> f32 {
    power.sort_by(|a, b| b.total_cmp(a));
    power.into_iter().skip(blockers).sum()
}
struct Card {
    body: bool,
    land: bool,
    instant: bool,
    sorcery: bool,
    artifact: bool,
    walker: bool,
    enchantment: bool,
    token: bool,
    ready: bool,
    flying: bool,
    menace: bool,
    reach: bool,
    touch: bool,
    first: bool,
    vigilance: bool,
    lifelink: bool,
    trample: bool,
    indestructible: bool,
    cost: f32,
    power: f32,
    tough: f32,
    remaining: f32,
    loyalty: f32,
    plus: f32,
    other: f32,
    roles: u16,
}
impl Card {
    fn roles(&self, out: &mut [f32]) {
        for (i, v) in out.iter_mut().enumerate() {
            *v += flag(self.roles & (1 << i) != 0) / 3.;
        }
    }
}
