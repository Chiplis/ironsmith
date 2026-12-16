//! London decisions for a four-of land package. Compute the probability of
//! seeing all three pieces by turn four or two with a Map by turn three.
//! This is a draw model. It does not assume the tutor will actually resolve.
use crate::{GameState, PlayerId, interaction::List};
use ironsmith::ObjectId;

const NAMES: [&str; 4] = [
    "Urza's Mine",
    "Urza's Power Plant",
    "Urza's Tower",
    "Expedition Map",
];
pub fn supported(list: &List) -> bool {
    list.values().sum::<usize>() == 60 && NAMES.iter().all(|&k| list.get(k) == Some(&4))
}
pub fn mark(name: &str) -> u8 {
    NAMES.iter().position(|&k| k == name).map_or(0, |i| 1 << i)
}
pub fn role(g: &GameState, id: ObjectId) -> u8 {
    if g.is_face_down(id) {
        return 0;
    }
    g.object(id).map_or(0, |o| mark(o.name.as_str()))
}

// Track which categories are still missing. Each unseen category has all
// four copies remaining. A duplicate and an unrelated card are identical
// for this event, so the 16 states suffice without enumerating card order.
fn reach(start: u8, mut left: usize, draws: usize) -> f64 {
    let mut mass = [0.; 16];
    mass[start as usize] = 1.;
    for _ in 0..draws {
        let mut next = [0.; 16];
        for (mask, pr) in mass.into_iter().enumerate() {
            if pr == 0. {
                continue;
            }
            let mut rest = pr;
            for bit in [1, 2, 4, 8] {
                if mask & bit == 0 {
                    let step = pr * 4. / (left as f64);
                    next[mask | bit] += step;
                    rest -= step;
                }
            }
            next[mask] += rest;
        }
        mass = next;
        left -= 1;
    }
    mass.into_iter()
        .enumerate()
        .map(|(i, p)| match (i & 7).count_ones() {
            3 => p,
            2 if i & 8 != 0 => p,
            // Drawing the third land on turn four is sufficient. A Map drawn
            // on the last draw has no credit in this conservative proxy.
            2 => p * 4. / (left as f64),
            _ => 0.,
        })
        .sum()
}

pub fn redraw(g: &GameState, p: PlayerId) -> Option<bool> {
    let hand = &g.players[p.index()].hand;
    if hand.len() != 7 {
        return None;
    }
    let mut lands = 0;
    let mut mask = 0;
    for &id in hand {
        let o = g.object(id)?;
        lands += usize::from(o.is_land());
        mask |= role(g, id);
    }
    if lands < 2 || lands > 5 {
        return None;
    }
    let draws = 2 + usize::from(g.turn.active_player != p);
    let now = reach(mask, 53, draws);
    let fresh = reach(0, 60, draws + 7);
    // One fewer card is expensive. Seek a new seven only for a meaningful
    // gain, and apply this override only before the first mulligan.
    Some(now + 0.15 < fresh)
}
pub fn retention(mask: u8) -> i32 {
    let distinct = (mask & 7).count_ones() as i32;
    12 * distinct + if distinct < 3 && mask & 8 != 0 { 10 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_maps_and_natural_draws_are_different() {
        assert_eq!(reach(3, 53, 0), 4. / 53.);
        assert_eq!(reach(11, 53, 0), 1.);
        assert!((reach(3, 53, 1) - (8. / 53. + 45. / 53. * 4. / 52.)).abs() < 1e-12);
        assert!((reach(0, 60, 9) - 0.2869482678884798).abs() < 1e-10);
        assert!((reach(0, 60, 10) - 0.35292719792886534).abs() < 1e-10);
        assert!(retention(7) > retention(11));
        assert!(retention(11) > retention(3));
    }
    #[test]
    fn four_of_model_requires_exact_counts() {
        let mut deck: List = NAMES.map(|n| (n.to_string(), 4)).into_iter().collect();
        deck.insert("Other".into(), 44);
        assert!(supported(&deck));
        deck.insert("Expedition Map".into(), 3);
        deck.insert("Other".into(), 45);
        assert!(!supported(&deck));
    }
}
