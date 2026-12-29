pub use ironsmith_core::mana::*;

/// Host limit on payment slots after expanding generic and X mana.
/// CR 601.2b allows announcing arbitrarily large X (up to `u32::MAX`) before
/// payment; unpayable announcements must fail cleanly instead of allocating
/// gigabytes of `Vec<Vec<ManaSymbol>>`.
pub(crate) const MAX_EXPANDED_GENERIC_PIPS: usize = crate::events::mana::MATERIALIZED_MANA_LIMIT;

/// Count the slots before allocating. The caller resolves the X binding:
/// a solver probing a candidate X can intentionally override a bound value.
pub(crate) fn unit_count(cost: &ManaCost, x_value: u32) -> u64 {
    let x_value = u64::from(x_value);
    cost.pips()
        .iter()
        .map(|pip| match pip.as_slice() {
            [ManaSymbol::Generic(amount)] => u64::from(*amount),
            [ManaSymbol::X] => x_value,
            _ => 1,
        })
        .fold(0, u64::saturating_add)
}

pub(crate) fn validate_payment_units(
    cost: &ManaCost,
    x_value: u32,
) -> Result<(), crate::effects::ExecutionError> {
    let requested = unit_count(cost, x_value);
    if requested > MAX_EXPANDED_GENERIC_PIPS as u64 {
        return Err(crate::effects::ExecutionError::ResourceLimitExceeded {
            resource: "mana payment units",
            requested: u128::from(requested),
            maximum: MAX_EXPANDED_GENERIC_PIPS as u128,
        });
    }
    Ok(())
}

/// Expand a price in printed order using the caller's resolved X and the
/// symbols the payer may pay with life. An oversized price is a resource error,
/// distinct from the empty list returned for a free payment.
pub(crate) fn try_unit_payment_pips(
    cost: &ManaCost,
    x_value: u32,
    life_payments: ManaLifePayments,
) -> Result<Vec<Vec<ManaSymbol>>, crate::effects::ExecutionError> {
    validate_payment_units(cost, x_value)?;
    let mut pips = Vec::new();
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
        pips.extend((0..units).map(|_| vec![ManaSymbol::Generic(1)]));
    }
    Ok(pips)
}
