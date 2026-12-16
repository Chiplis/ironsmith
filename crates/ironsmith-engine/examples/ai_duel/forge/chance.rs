// SPDX-License-Identifier: GPL-3.0-or-later
//! PlayerControllerAi coin and die decisions. IronSmith rolls the dice and
//! coins. Only choices made by the player advance the controller's RNG.
use super::*;

pub(super) fn confirm(g: &GameState, c: &BooleanContext) -> Option<bool> {
    if !c.description.contains(" (rolled ") && !c.description.starts_with("Die result ") {
        return None;
    }
    let src = g.object(c.source?)?;
    src.abilities.iter().find_map(|a| {
        let AbilityKind::Static(s) = &a.kind else {
            return None;
        };
        let spec = s.die_roll_result_adjustment_spec()?;
        // Forge always selects a swap but skips paid rerolls and adjustments.
        Some(spec.exchange_with_source_base_pt)
    })
}

pub(super) fn option(c: &SelectOptionsContext, m: &mut Memory) -> Option<usize> {
    if c.min != 1 || c.max != 1 || c.options.is_empty() {
        return None;
    }
    let legal = || c.options.iter().filter(|o| o.legal);
    if let [a, b] = c.options.as_slice() {
        let pair = [a.description.as_str(), b.description.as_str()];
        if matches!(pair, ["Heads", "Tails"] | ["Tails", "Heads"]) {
            if !a.legal || !b.legal {
                return legal().next().map(|o| o.index);
            }
            let heads = m.bits(1) != 0;
            return Some(if (pair[0] == "Heads") == heads {
                a.index
            } else {
                b.index
            });
        }
        if pair
            .iter()
            .all(|s| s.starts_with("Keep Heads (") || s.starts_with("Keep Tails ("))
        {
            // FlipCoinEffect passes BOTH_CHOICES and call=true when both
            // faces occur, even with NoCall. Its true result means Heads.
            // Equal faces can have different individual calls in IronSmith.
            return legal()
                .min_by_key(|o| {
                    (
                        !o.description.starts_with("Keep Heads ("),
                        !o.description.ends_with("(win)"),
                    )
                })
                .map(|o| o.index);
        }
    }
    if !c.options.iter().all(|o| {
        let s = o.description.as_str();
        (s.starts_with("Ignore die ") && s.contains(" (rolled "))
            || (s.starts_with("Die ") && s.contains(" (result "))
            || matches!(
                s,
                "Exchange with base power" | "Exchange with base toughness"
            )
    }) {
        return None;
    }
    let count = legal().count();
    let index = if count > 1 {
        m.roll(count as u64) as usize
    } else {
        0
    };
    legal().nth(index).map(|o| o.index)
}
