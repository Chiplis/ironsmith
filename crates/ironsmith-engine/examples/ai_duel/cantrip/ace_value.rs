//! Actor-relative distilled evaluator shared by IronSmith and the external
//! sparring adapter. Card identities add regularized residuals to board terms.
use std::{collections::BTreeMap, sync::OnceLock};

pub struct Model {
    coefficients: [f32; 29],
    cards: BTreeMap<String, [f32; 2]>,
}

#[derive(Default)]
pub struct Side {
    pub life: i32,
    pub hand: usize,
    pub active: bool,
    lands: f32,
    bodies: f32,
    others: f32,
    attack: f32,
    toughness: f32,
    largest: f32,
    ready: f32,
    residual: f32,
}

impl Side {
    pub fn new(life: i32, hand: usize, active: bool) -> Self {
        Self {
            life,
            hand,
            active,
            ..Self::default()
        }
    }

    pub fn add(
        &mut self,
        model: &Model,
        name: &str,
        land: bool,
        body: bool,
        tapped: bool,
        power: i32,
        toughness: i32,
    ) {
        if land {
            self.lands += 1.;
        } else {
            self.others += 1.;
        }
        if body {
            self.bodies += 1.;
            self.others -= 1.;
            let p = power.max(0) as f32;
            self.attack += p;
            self.toughness += toughness.max(0) as f32;
            self.largest = self.largest.max(p);
            if !tapped {
                self.ready += p;
            }
        }
        if let Some([v, _]) = model.cards.get(name) {
            self.residual += v;
        }
    }

    pub(super) fn terms(&self, enemy: i32) -> [f32; 14] {
        [
            u8::from(self.active) as f32,
            self.life.min(28) as f32 / 10.,
            self.life.min(8) as f32 / 4.,
            self.hand as f32 / 4.,
            self.lands.min(3.) / 3.,
            self.lands.min(8.) / 6.,
            self.others / 4.,
            self.bodies / 4.,
            self.attack / 8.,
            self.toughness / 8.,
            self.largest / 4.,
            self.ready / 8.,
            (self.attack / enemy.max(1) as f32).min(1.),
            u8::from(self.attack >= enemy as f32) as f32,
        ]
    }
}

impl Model {
    #[allow(dead_code)]
    pub fn from_file(path: &str) -> Result<&'static Self, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let (coefficients, cards): ([f32; 29], BTreeMap<String, [f32; 2]>) =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if coefficients
            .iter()
            .chain(cards.values().flatten())
            .any(|v| !v.is_finite() || v.abs() > 20.)
        {
            return Err("invalid card value parameters".into());
        }
        Ok(Box::leak(Box::new(Self {
            coefficients,
            cards,
        })))
    }

    pub fn load() -> Result<&'static Self, String> {
        static WEIGHTS: OnceLock<Result<Model, String>> = OnceLock::new();
        WEIGHTS
            .get_or_init(|| {
                let (coefficients, cards) = serde_json::from_slice(crate::CARD_WEIGHTS)
                    .map_err(|e| e.to_string())?;
                Ok(Self {
                    coefficients,
                    cards,
                })
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    pub fn score<'a>(&self, sides: &[Side; 2], hand: impl Iterator<Item = &'a str>) -> f32 {
        let mut z = self.coefficients[0] + sides[0].residual - sides[1].residual;
        for (i, side) in sides.iter().enumerate() {
            for (j, v) in side.terms(sides[1 - i].life).into_iter().enumerate() {
                z += self.coefficients[1 + i * 14 + j] * v;
            }
        }
        for name in hand {
            if let Some([_, v]) = self.cards.get(name) {
                z += v;
            }
        }
        1. / (1. + (-z).exp())
    }
}
