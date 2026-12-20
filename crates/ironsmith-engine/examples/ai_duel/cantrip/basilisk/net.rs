//! KernelPolicyValueNet-8 forward pass. The checkpoint stores PyTorch linear
//! weights in [out, in] order. Transpose once so the inner loop is contiguous
//! and zero columns (notably empty zones) cost very little on native and wasm.
use std::sync::OnceLock;
type Hidden = [f32; 64];

#[derive(Default)]
pub(super) struct Input {
    pub state: Vec<f32>,
    pub nodes: Vec<([f32; 98], usize, usize)>,
    pub edges: Vec<([f32; 41], usize, usize)>,
    pub actions: Vec<[f32; 195]>,
    pub refs: Vec<([f32; 25], usize, usize)>,
}
pub(super) struct Scores {
    pub logits: Vec<f32>,
    pub value: f32,
}

struct Layer {
    columns: Vec<Hidden>,
    bias: Hidden,
}
struct Encoder(Layer, Layer);
struct Head(Layer, Hidden, f32);
pub(super) struct Net {
    embeddings: Vec<[f32; 16]>,
    object: Encoder,
    edge: Encoder,
    update: Encoder,
    state: Encoder,
    reference: Encoder,
    action: Encoder,
    scorer: Head,
    value: Head,
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn read<const N: usize>(&mut self) -> [f32; N] {
        let (bytes, rest) = self.0.split_at(N * 4);
        self.0 = rest;
        std::array::from_fn(|i| f32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap()))
    }
    fn layer(&mut self, width: usize) -> Layer {
        let mut columns = vec![[0.; 64]; width];
        for i in 0..64 {
            for column in &mut columns {
                column[i] = self.read::<1>()[0];
            }
        }
        Layer {
            columns,
            bias: self.read(),
        }
    }
    fn encoder(&mut self, width: usize) -> Encoder {
        Encoder(self.layer(width), self.layer(64))
    }
    fn head(&mut self, width: usize) -> Head {
        Head(self.layer(width), self.read(), self.read::<1>()[0])
    }
}
impl Layer {
    fn apply(&self, inputs: &[&[f32]]) -> Hidden {
        let mut out = self.bias;
        let mut columns = self.columns.as_slice();
        for input in inputs {
            let (cols, rest) = columns.split_at(input.len());
            columns = rest;
            for (&x, col) in input.iter().zip(cols) {
                if x != 0. {
                    for (y, &w) in out.iter_mut().zip(col) {
                        *y += x * w;
                    }
                }
            }
        }
        debug_assert!(columns.is_empty());
        out.map(f32::tanh)
    }
}
impl Encoder {
    fn run(&self, inputs: &[&[f32]]) -> Hidden {
        self.1.apply(&[&self.0.apply(inputs)])
    }
}
impl Head {
    fn run(&self, inputs: &[&[f32]]) -> f32 {
        self.0
            .apply(inputs)
            .iter()
            .zip(&self.1)
            .fold(self.2, |v, (x, w)| v + x * w)
    }
}
fn add(dst: &mut [f32], src: &Hidden) {
    for (d, s) in dst.iter_mut().zip(src) {
        *d += s;
    }
}
impl Net {
    fn load(data: &[u8; 741960]) -> Self {
        let mut reader = Reader(data);
        let net = Self {
            embeddings: (0..193).map(|_| reader.read()).collect(),
            object: reader.encoder(114),
            edge: reader.encoder(169),
            update: reader.encoder(128),
            state: reader.encoder(1499),
            reference: reader.encoder(89),
            action: reader.encoder(259),
            scorer: reader.head(128),
            value: reader.head(64),
        };
        assert!(reader.0.is_empty());
        net
    }
    pub fn three() -> &'static Self {
        static MODEL: OnceLock<Net> = OnceLock::new();
        MODEL.get_or_init(|| Net::load(include_bytes!("b3.f32le")))
    }
    pub fn four() -> &'static Self {
        static MODEL: OnceLock<Net> = OnceLock::new();
        MODEL.get_or_init(|| Net::load(include_bytes!("b4.f32le")))
    }
    pub fn score(&self, input: &Input) -> Scores {
        let mut nodes: Vec<_> = input
            .nodes
            .iter()
            .map(|(x, card, _)| self.object.run(&[x, &self.embeddings[*card]]))
            .collect();
        let mut messages = vec![[0.; 64]; nodes.len()];
        for (edge, a, b) in &input.edges {
            let msg = self.edge.run(&[edge, &nodes[*a], &nodes[*b]]);
            add(&mut messages[*a], &msg);
            add(&mut messages[*b], &msg);
        }
        let mut pooled = [0.; 1280];
        for ((node, edges), (_, _, group)) in nodes.iter_mut().zip(messages).zip(&input.nodes) {
            *node = self.update.run(&[node, &edges]);
            add(&mut pooled[group * 64..][..64], node);
        }
        let state = self.state.run(&[&input.state, &pooled]);
        let mut refs = vec![[0.; 64]; input.actions.len()];
        for (x, row, node) in &input.refs {
            add(&mut refs[*row], &self.reference.run(&[x, &nodes[*node]]));
        }
        let logits = input
            .actions
            .iter()
            .zip(refs)
            .map(|(x, r)| {
                let action = self.action.run(&[x, &r]);
                self.scorer.run(&[&state, &action])
            })
            .collect();
        Scores {
            logits,
            value: self.value.run(&[&state]),
        }
    }
}
