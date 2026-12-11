pub use ironsmith_core::mana::*;

/// Expand a price in printed order using the caller's resolved X and the
/// symbols the payer may pay with life.
pub(crate) fn unit_payment_pips(
    cost: &ManaCost,
    x_value: u32,
    life_payments: ManaLifePayments,
) -> Vec<Vec<ManaSymbol>> {
    let mut pips = Vec::new();
    for pip in cost.pips() {
        let units = match pip.as_slice() {
            [ManaSymbol::Generic(n)] => u32::from(*n),
            [ManaSymbol::X] => x_value,
            // K'rrik, Son of Yawgmoth: "for each {B} in a cost" includes a
            // hybrid symbol with a black half ({W/B}, {2/B}); paying life for
            // it is one more alternative for that one symbol.
            alternatives => {
                let mut alternatives = alternatives.to_vec();
                if let Some(life) = life_payments.life_for_pip(&alternatives) {
                    alternatives.push(ManaSymbol::Life(life));
                }
                pips.push(alternatives);
                continue;
            }
        };
        pips.extend((0..units).map(|_| vec![ManaSymbol::Generic(1)]));
    }
    pips
}
