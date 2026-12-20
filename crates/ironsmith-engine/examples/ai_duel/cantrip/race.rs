//! Halving search over matched, independent hidden worlds. All values are
//! actor-relative win probabilities. Never compare across different worlds.
#[derive(Default, Clone, Copy, Debug)]
pub struct Evidence {
    n: u32,
    gain: f32,
    downside: f32,
}
impl Evidence {
    pub fn add(&mut self, base: f32, alternative: f32) {
        let delta = alternative - base;
        self.n += 1;
        self.gain += delta;
        self.downside += (-delta).max(0.);
    }

    // Discount swings in the wrong direction. A single lucky draw is
    // insufficient, and volatile lines have to beat a higher threshold.
    pub fn rank(self) -> f32 {
        (self.gain - self.downside) / self.n.max(1) as f32
    }
    pub fn confirmed(self) -> bool {
        self.n >= 2 && self.rank() >= 0.024 && self.downside <= 0.025 * self.n as f32
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verifies_independent_gains_and_charges_reversals() {
        let mut e = Evidence::default();
        e.add(0.2, 0.6);
        assert!(!e.confirmed());
        let mut bad = e;
        bad.add(0.7, 0.55);
        assert!(!bad.confirmed());
        e.add(0.6, 0.63);
        assert!(e.confirmed());
    }
}
