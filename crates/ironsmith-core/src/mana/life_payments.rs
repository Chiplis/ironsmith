//! Mana symbols a player may pay with life instead of mana.
//!
//! K'rrik, Son of Yawgmoth: "For each {B} in a cost, you may pay 2 life rather
//! than pay that mana." The permission is parametric in the mana symbol and
//! the life price, so the same reading covers any colored or colorless symbol.
use super::{ManaCost, ManaSymbol};
use crate::tag::TagKeyWalk;

/// The symbols a payment may pay with life, and the life each one costs.
///
/// Indexed W, U, B, R, G, C; `0` means that symbol has no life alternative.
/// When several permissions cover one symbol the cheapest is kept: paying
/// less life for the same symbol is never worse for the payer.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, TagKeyWalk)]
pub struct ManaLifePayments {
    life: [u8; 6],
}

impl ManaLifePayments {
    pub const NONE: Self = Self { life: [0; 6] };

    /// A request mask for [`Self::intersect`]: the payer wants every life
    /// alternative their permissions allow. Never a permission itself.
    pub const ALL_REQUESTED: Self = Self { life: [u8::MAX; 6] };

    /// The one permission "pay `life` life for each `symbol`".
    pub fn single(symbol: ManaSymbol, life: u8) -> Self {
        let mut payments = Self::NONE;
        payments.grant(symbol, life);
        payments
    }

    /// Symbols such a permission can name: one colored or colorless mana.
    pub fn supports_symbol(symbol: ManaSymbol) -> bool {
        Self::slot(symbol).is_some()
    }

    fn slot(symbol: ManaSymbol) -> Option<usize> {
        Some(match symbol {
            ManaSymbol::White => 0,
            ManaSymbol::Blue => 1,
            ManaSymbol::Black => 2,
            ManaSymbol::Red => 3,
            ManaSymbol::Green => 4,
            ManaSymbol::Colorless => 5,
            _ => return None,
        })
    }

    const SYMBOLS: [ManaSymbol; 6] = [
        ManaSymbol::White,
        ManaSymbol::Blue,
        ManaSymbol::Black,
        ManaSymbol::Red,
        ManaSymbol::Green,
        ManaSymbol::Colorless,
    ];

    /// Adds a permission, keeping the cheaper price for a symbol already covered.
    pub fn grant(&mut self, symbol: ManaSymbol, life: u8) {
        let Some(slot) = Self::slot(symbol) else { return };
        if life == 0 {
            return;
        }
        let current = &mut self.life[slot];
        *current = if *current == 0 { life } else { (*current).min(life) };
    }

    pub fn union(mut self, other: Self) -> Self {
        for (symbol, life) in other.iter() {
            self.grant(symbol, life);
        }
        self
    }

    /// These permissions, limited to the symbols `requested` also names: a
    /// caller's request narrows what the payer may pay with life, at the
    /// prices these permissions set.
    pub fn intersect(mut self, requested: Self) -> Self {
        for (price, wanted) in self.life.iter_mut().zip(requested.life) {
            if wanted == 0 {
                *price = 0;
            }
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.life.iter().all(|life| *life == 0)
    }

    /// Life that pays one `symbol`, if this permits it.
    pub fn life_for(&self, symbol: ManaSymbol) -> Option<u8> {
        Self::slot(symbol)
            .map(|slot| self.life[slot])
            .filter(|life| *life > 0)
    }

    /// Cheapest life alternative for a pip whose alternatives include a
    /// covered symbol ({W/B}, {2/B} for a {B} permission). A pip that already
    /// has a life alternative (Phyrexian mana) is left alone.
    pub fn life_for_pip(&self, alternatives: &[ManaSymbol]) -> Option<u8> {
        if alternatives
            .iter()
            .any(|symbol| matches!(symbol, ManaSymbol::Life(_)))
        {
            return None;
        }
        alternatives
            .iter()
            .filter_map(|symbol| self.life_for(*symbol))
            .min()
    }

    /// Permitted symbols with their life prices, in W U B R G C order.
    pub fn iter(&self) -> impl Iterator<Item = (ManaSymbol, u8)> + '_ {
        Self::SYMBOLS
            .into_iter()
            .zip(self.life)
            .filter(|(_, life)| *life > 0)
    }

    /// Whether any permission could matter for `cost`: it names a colored or
    /// colorless symbol. Callers skip the permission scan otherwise.
    pub fn cost_may_use(cost: &ManaCost) -> bool {
        cost.pips()
            .iter()
            .flatten()
            .any(|symbol| Self::supports_symbol(*symbol))
    }

    /// The permissions that matter for `cost`: those whose symbol it names.
    pub fn restricted_to(&self, cost: &ManaCost) -> Self {
        let mut restricted = Self::NONE;
        for pip in cost.pips() {
            for symbol in pip {
                if let Some(life) = self.life_for(*symbol) {
                    restricted.grant(*symbol, life);
                }
            }
        }
        restricted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_cheaper_price_and_ignores_unsupported_symbols() {
        let mut payments = ManaLifePayments::single(ManaSymbol::Red, 3);
        payments.grant(ManaSymbol::Red, 2);
        payments.grant(ManaSymbol::Generic(1), 2);
        payments.grant(ManaSymbol::Black, 4);
        assert_eq!(payments.life_for(ManaSymbol::Red), Some(2));
        assert_eq!(payments.life_for(ManaSymbol::Black), Some(4));
        assert_eq!(payments.life_for(ManaSymbol::Generic(1)), None);
        assert_eq!(
            payments.life_for_pip(&[ManaSymbol::Black, ManaSymbol::Red]),
            Some(2)
        );
        assert_eq!(
            payments.life_for_pip(&[ManaSymbol::Red, ManaSymbol::Life(2)]),
            None
        );
    }

    #[test]
    fn restriction_keeps_only_symbols_the_cost_names() {
        let payments =
            ManaLifePayments::single(ManaSymbol::Red, 2).union(ManaLifePayments::single(ManaSymbol::Black, 2));
        let cost = ManaCost::from_pips(vec![vec![ManaSymbol::Generic(1)], vec![ManaSymbol::White, ManaSymbol::Red]]);
        let restricted = payments.restricted_to(&cost);
        assert_eq!(restricted, ManaLifePayments::single(ManaSymbol::Red, 2));
        assert!(payments
            .restricted_to(&ManaCost::from_pips(vec![vec![ManaSymbol::Green]]))
            .is_empty());
    }
}
