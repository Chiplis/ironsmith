//! Compact direct policy. Input is one Cantrip schema-4 observation from
//! the v125 adapter. The caller owns the mapping from options to legal actions.
use std::convert::TryInto;

const PARAMS: usize = 75_009;
const WIDTH: usize = 64;
type Result<T> = std::result::Result<T, &'static str>;

fn take<'a>(bytes: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (v, rest) = bytes.split_at_checked(n).ok_or("truncated input")?;
    *bytes = rest;
    Ok(v)
}

fn half(bits: u16) -> Result<f32> {
    let exp = (bits >> 10) & 31;
    let frac = bits & 1023;
    let v = match exp {
        0 => frac as f32 * (1.0 / 16_777_216.0),
        31 => return Err("non-finite observation"),
        _ => f32::from_bits(((exp as u32 + 112) << 23) | ((frac as u32) << 13)),
    };
    Ok(if bits & 0x8000 != 0 { -v } else { v })
}

struct Token<'a> {
    head: &'a [u8],
    x: [f32; 96],
}
impl Token<'_> {
    fn card(&self) -> usize {
        u16::from_le_bytes([self.head[1], self.head[2]]) as usize
    }
    fn cat(&self, i: usize) -> usize {
        self.head[3 + i] as usize
    }
}

fn decode(mut bytes: &[u8]) -> Result<(Vec<Token<'_>>, usize)> {
    let h = take(&mut bytes, 6)?;
    let (n, start, k) = (h[2] as usize, h[3] as usize, h[4] as usize);
    if h[0] != 4
        || h[5] != 0
        || !matches!(h[1], 32 | 64 | 128)
        || n > h[1] as usize
        || start < 3
        || k < 2
        || start + k != n
    {
        return Err("unsupported layout");
    }
    let legal = take(&mut bytes, k.div_ceil(8))?;
    if (0..8 * legal.len()).any(|i| (legal[i / 8] & (1 << (i % 8)) != 0) != (i < k)) {
        return Err("invalid mask");
    }
    let mut tokens = Vec::with_capacity(n);
    for i in 0..n {
        let head = take(&mut bytes, 28)?;
        if head[0] == 0
            || head[0] > 8
            || (i >= start && head[0] != 7)
            || head[12..16].iter().any(|&p| p != 255 && p as usize >= n)
        {
            return Err("invalid token");
        }
        let mut x = [0.; 96];
        for (j, mask) in head[16..].iter().enumerate() {
            let mut mask = *mask;
            while mask != 0 {
                let bit = mask.trailing_zeros() as usize;
                let v = take(&mut bytes, 2)?;
                x[j * 8 + bit] = half(u16::from_le_bytes([v[0], v[1]]))?;
                mask &= mask - 1;
            }
        }
        tokens.push(Token { head, x });
    }
    if !bytes.is_empty()
        || tokens[0].head[0] != 1
        || tokens[1].head[0] != 2
        || tokens[2].head[0] != 2
        || tokens[0].cat(3) > 12
        || tokens[0].cat(4) > 27
        || tokens[1].x[18] + tokens[2].x[18] != 1.
    {
        return Err("invalid duel");
    }
    Ok((tokens, start))
}

fn state(ts: &[Token]) -> [f32; 91] {
    let mut s = [0.; 91];
    let me = if ts[1].x[18] > 0. { 1 } else { 2 };
    for (i, seat) in [me, 3 - me].into_iter().enumerate() {
        for (j, f) in [0, 1, 4, 6, 7, 8, 9, 10, 11, 12, 13, 19, 20]
            .into_iter()
            .enumerate()
        {
            s[13 * i + j] = ts[seat].x[f];
        }
    }
    for t in ts {
        if t.head[0] != 3 || !matches!(t.cat(2), 1 | 2) {
            continue;
        }
        let at = 26 + 9 * (t.cat(2) - 1);
        let b = &mut s[at..at + 9];
        let x = &t.x;
        if t.cat(0) == 8 {
            b[8] += 1.;
        }
        if t.cat(0) != 6 {
            continue;
        }
        b[0] += 1.;
        let ready = if x[76] == 0. { 1. } else { 0. };
        if x[8] > 0. {
            b[1] += 1.;
            b[2] += ready;
        }
        if x[5] > 0. {
            b[3] += 1.;
            b[4] += ready;
            b[5] += x[0];
            b[6] += x[1];
            b[7] += x[80];
        }
    }
    for b in s[26..44].chunks_exact_mut(9) {
        for (v, scale) in b.iter_mut().zip([8., 6., 6., 4., 4., 2., 2., 4., 2.]) {
            *v /= scale;
        }
    }
    for (j, f) in [0, 6, 7, 8, 28, 30].into_iter().enumerate() {
        s[44 + j] = ts[0].x[f];
    }
    s[50 + ts[0].cat(3)] = 1.;
    s[63 + ts[0].cat(4)] = 1.;
    s
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    debug_assert_eq!(a.len(), b.len());
    let mut acc = [0.; 8];
    let n = a.len() / 8 * 8;
    for (x, y) in a[..n].chunks_exact(8).zip(b[..n].chunks_exact(8)) {
        for i in 0..8 {
            acc[i] += x[i] * y[i];
        }
    }
    acc.iter().sum::<f32>() + a[n..].iter().zip(&b[n..]).map(|(x, y)| x * y).sum::<f32>()
}

struct Linear {
    weights: Vec<f32>,
    bias: Vec<f32>,
}
impl Linear {
    fn read(data: &mut &[f32], width: usize, n: usize) -> Self {
        let (weights, rest) = data.split_at(width * n);
        let (bias, rest) = rest.split_at(n);
        *data = rest;
        Self {
            weights: weights.to_vec(),
            bias: bias.to_vec(),
        }
    }
    fn run<const N: usize>(&self, x: &[f32]) -> [f32; N] {
        debug_assert_eq!(N, self.bias.len());
        let mut out = [0.; N];
        for (i, w) in self.weights.chunks_exact(x.len()).enumerate() {
            out[i] = dot(w, x) + self.bias[i];
        }
        out
    }
}

fn silu(mut x: [f32; WIDTH]) -> [f32; WIDTH] {
    for v in &mut x {
        *v /= 1. + (-*v).exp();
    }
    x
}
struct Block {
    fc: Linear,
    scale: [f32; WIDTH],
    shift: [f32; WIDTH],
}
impl Block {
    fn read(data: &mut &[f32], width: usize) -> Self {
        let fc = Linear::read(data, width, WIDTH);
        let (scale, rest) = data.split_at(WIDTH);
        let (shift, rest) = rest.split_at(WIDTH);
        *data = rest;
        Self {
            fc,
            scale: scale.try_into().unwrap(),
            shift: shift.try_into().unwrap(),
        }
    }
    fn run(&self, x: &[f32]) -> [f32; WIDTH] {
        let mut h = self.fc.run::<WIDTH>(x);
        let mean = h.iter().sum::<f32>() / 64.;
        for v in &mut h {
            *v -= mean;
        }
        let inv = 1. / (dot(&h, &h) / 64. + 1e-5).sqrt();
        for (i, v) in h.iter_mut().enumerate() {
            *v = *v * inv * self.scale[i] + self.shift[i];
        }
        silu(h)
    }
}
fn cosine(a: &[f32], b: &[f32]) -> f32 {
    dot(a, b) / (dot(a, a).sqrt().max(1e-12) * dot(b, b).sqrt().max(1e-12))
}

pub struct CompactPolicy {
    context: Block,
    action: Block,
    joint: Block,
    hidden: Linear,
    effect: Linear,
    goal_hidden: Linear,
    goal: Linear,
    direct: Linear,
    table: Vec<f32>,
}
impl CompactPolicy {
    pub fn load(mut bytes: &[u8], names_sha256: &[u8; 32]) -> Result<Self> {
        if take(&mut bytes, 8)? != b"ISJEPA01" || take(&mut bytes, 32)? != names_sha256 {
            return Err("wrong model or vocabulary");
        }
        let rows = u32::from_le_bytes(take(&mut bytes, 4)?.try_into().unwrap()) as usize;
        if !(1..=65536).contains(&rows) || bytes.len() != 4 * (PARAMS + rows * WIDTH) {
            return Err("wrong weight count");
        }
        let values: Vec<_> = bytes
            .chunks_exact(4)
            .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
            .collect();
        if !values.iter().all(|v| v.is_finite()) {
            return Err("non-finite weights");
        }
        let mut data = values.as_slice();
        let model = Self {
            context: Block::read(&mut data, 91),
            action: Block::read(&mut data, 165),
            joint: Block::read(&mut data, 192),
            hidden: Linear::read(&mut data, 64, 64),
            effect: Linear::read(&mut data, 64, 256),
            goal_hidden: Linear::read(&mut data, 128, 64),
            goal: Linear::read(&mut data, 64, 256),
            direct: Linear::read(&mut data, 64, 1),
            table: data.to_vec(),
        };
        if model.table.len() != rows * WIDTH {
            return Err("incorrect architecture");
        }
        Ok(model)
    }
    pub fn logits(&self, observation: &[u8]) -> Result<Vec<f32>> {
        let (ts, start) = decode(observation)?;
        if ts.iter().any(|t| t.card() >= self.table.len() / 64) {
            return Err("card outside vocabulary");
        }
        let ctx = self.context.run(&state(&ts));
        let mut actions = Vec::with_capacity(ts.len() - start);
        let mut input = [0.; 128];
        input[..64].copy_from_slice(&ctx);
        for t in &ts[start..] {
            if t.cat(7) >= 30 || t.cat(8) >= 13 {
                return Err("bad action category");
            }
            let mut v = [0.; 165];
            v[t.cat(7)] = 1.;
            v[30 + t.cat(8)] = 1.;
            v[43..57].copy_from_slice(&t.x[..14]);
            let mut card = 0;
            if t.head[12] != 255 {
                let r = &ts[t.head[12] as usize];
                v[57..79].copy_from_slice(&r.x[..22]);
                v[79..99].copy_from_slice(&r.x[69..89]);
                v[99] = r.cat(1) as f32;
                v[100] = r.cat(2) as f32;
                card = r.card();
            }
            v[101..].copy_from_slice(&self.table[card * 64..card * 64 + 64]);
            let a = self.action.run(&v);
            for i in 0..64 {
                input[64 + i] += a[i];
            }
            actions.push(a);
        }
        for v in &mut input[64..] {
            *v /= actions.len() as f32;
        }
        let g = self.goal.run::<256>(&silu(self.goal_hidden.run(&input)));
        let mut logits = Vec::with_capacity(actions.len());
        for a in actions {
            let mut row = [0.; 192];
            row[..64].copy_from_slice(&ctx);
            row[64..128].copy_from_slice(&a);
            for i in 0..64 {
                row[128 + i] = a[i] * ctx[i];
            }
            let h = silu(self.hidden.run(&self.joint.run(&row)));
            let e = self.effect.run::<256>(&h);
            let s = self.direct.run::<1>(&h)[0]
                + 4. * cosine(&g[..128], &e[..128])
                + 2. * cosine(&g[128..], &e[128..]);
            if !s.is_finite() {
                return Err("non-finite score");
            }
            logits.push(s);
        }
        Ok(logits)
    }
    pub fn choose(&self, observation: &[u8]) -> Result<usize> {
        let scores = self.logits(observation)?;
        Ok((1..scores.len()).fold(0, |best, i| if scores[i] > scores[best] { i } else { best }))
    }
}
