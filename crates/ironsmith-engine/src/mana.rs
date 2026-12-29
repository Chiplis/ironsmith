pub use ironsmith_core::mana::*;

/// Hard bound on expanding generic/X mana pips into individual `{1}` slots.
/// CR 601.2b allows announcing arbitrarily large X (up to `u32::MAX`) before
/// payment; unpayable announcements must fail cleanly instead of allocating
/// gigabytes of `Vec<Vec<ManaSymbol>>`.
pub(crate) const MAX_EXPANDED_GENERIC_PIPS: usize = 4096;

/// Expand a price in printed order using the caller's resolved X and the
/// symbols the payer may pay with life. Returns `None` if generic/X expansion
/// exceeds `MAX_EXPANDED_GENERIC_PIPS`.
pub(crate) fn try_unit_payment_pips(
    cost: &ManaCost,
    x_value: u32,
    life_payments: ManaLifePayments,
) -> Option<Vec<Vec<ManaSymbol>>> {
    let mut pips = Vec::new();
    let mut total_generic = 0usize;
    for pip in cost.pips() {
        let units = match pip.as_slice() {
            [ManaSymbol::Generic(n)] => usize::from(*n),
            [ManaSymbol::X] => x_value as usize,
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
        total_generic = total_generic.saturating_add(units);
        if total_generic > MAX_EXPANDED_GENERIC_PIPS {
            return None;
        }
        pips.extend((0..units).map(|_| vec![ManaSymbol::Generic(1)]));
    }
    Some(pips)
}

/// Expand a price in printed order using the caller's resolved X and the
/// symbols the payer may pay with life.
pub(crate) fn unit_payment_pips(
    cost: &ManaCost,
    x_value: u32,
    life_payments: ManaLifePayments,
) -> Vec<Vec<ManaSymbol>> {
    try_unit_payment_pips(cost, x_value, life_payments).unwrap_or_default()
}
