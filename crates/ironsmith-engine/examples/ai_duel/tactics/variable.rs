//! Compare useful public breakpoints within the engine's offered X range.
use super::*;
use crate::position::Allocation;
use ironsmith::{CardType, decisions::context::NumberContext};
pub fn enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m) if m.planner.as_ref().is_some_and(|n|n.allocation()==Allocation::Variable))
}
fn sweep(g: &GameState, p: PlayerId, skies: bool, max: u32) -> Option<u32> {
    let mut delta = std::collections::BTreeMap::<u32, i64>::new();
    for &id in &g.battlefield {
        if g.is_face_down(id) {
            return None;
        }
        let o = g.object(id)?;
        if !o.is_creature()
            && !(skies
                && (o.card_types.contains(&CardType::Artifact)
                    || o.card_types.contains(&CardType::Enchantment)))
        {
            continue;
        }
        if mechanics::has(g, id, Key::Indestructible) {
            continue;
        }
        let mv = o.mana_cost.as_ref().map_or(0, |m| m.mana_value());
        let threshold = if skies { mv } else { 0 };
        if threshold > max {
            continue;
        }
        let unit = if o.is_creature() {
            20 + 8 * i64::from(g.calculated_power(id).unwrap_or(0).clamp(0, 1000))
        } else {
            8
        };
        let v = unit + i64::from(mv.min(10)) * 3;
        *delta.entry(threshold).or_default() += if g.controller_of(o) == p { -v } else { v };
    }
    let mut best = 0;
    let mut total = 0;
    let mut choice = None;
    for (mv, value) in delta {
        total += value;
        if total > best {
            choice = Some(mv);
            best = total;
        }
    }
    choice
}
// The engine bounds the announced number before checking payment.
// Estimate available mana independently. Count simple lands once and
// let the engine perform all checks on colors, taxes and restrictions.
fn available(g: &GameState, p: PlayerId) -> u32 {
    let pool = g.players[p.index()].mana_pool.total();
    (crate::interaction::mana_up(g, p.index()) as u32).saturating_add(pool as u32)
}
fn budget(available: u32, fixed: u32, copies: u32, maximum: u32) -> u32 {
    (available.saturating_sub(fixed) / copies.max(1)).min(maximum)
}
pub fn allow(g: &GameState, p: PlayerId, a: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id, .. } = a else {
        return true;
    };
    if g.is_face_down(*spell_id) {
        return true;
    }
    let Some(o) = g.object(*spell_id) else {
        return true;
    };
    match o.name.as_str() {
        "Wrath of the Skies" => sweep(
            g,
            p,
            true,
            available(g, p)
                .saturating_sub(2)
                .saturating_add(g.players[p.index()].energy_counters),
        )
        .is_some(),
        "Supreme Verdict" | "Day of Judgment" | "Wrath of God" | "Damnation" => {
            sweep(g, p, false, 0).is_some()
        }
        "Stonecoil Serpent" => available(g, p) > 0,
        _ => true,
    }
}
fn chalice(a: &Agent<'_>, p: PlayerId, max: u32) -> u32 {
    let count = |seat: usize, x: u32| {
        a.lists
            .profiles(seat)
            .filter(|(_, _, f)| {
                !f.contains_key("type.land")
                    && f.get("mana_value").copied().unwrap_or_default() as u32 == x
            })
            .map(|(_, n, _)| n as i32)
            .sum::<i32>()
    };
    (0..=max.min(3))
        .max_by_key(|&x| {
            (
                count(p.index() ^ 1, x) - count(p.index(), x),
                x == 1,
                std::cmp::Reverse(x),
            )
        })
        .unwrap()
}
pub fn number(a: &Agent<'_>, g: &GameState, c: &NumberContext) -> Option<u32> {
    let src = c.source?;
    if c.min >= c.max || g.is_face_down(src) {
        return None;
    }
    let o = g.object(src)?;
    if g.controller_of(o) != c.player
        || !matches!(o.zone, ironsmith::Zone::Stack | ironsmith::Zone::Hand)
    {
        return None;
    }
    let name = o.name.as_str();
    let energy = g.players[c.player.index()].energy_counters;
    let value = if c.is_x_value {
        let fixed = o.mana_cost.as_ref()?.mana_value();
        let cap = budget(
            available(g, c.player),
            fixed,
            if name == "Chalice of the Void" { 2 } else { 1 },
            c.max,
        );
        if cap < c.min {
            return None;
        }
        match name {
            "Wrath of the Skies" => sweep(g, c.player, true, cap.saturating_add(energy))
                .unwrap_or(0)
                .saturating_sub(energy),
            "Chalice of the Void" => chalice(a, c.player, cap),
            "Prismatic Ending" => cap.min(4),
            "March of Otherworldly Light" => cap.min(8),
            "Stonecoil Serpent"
            | "Wan Shi Tong, Librarian"
            | "Forth Eorlingas!"
            | "Nyxborn Hydra"
            | "Green Sun's Zenith"
            | "Nature's Rhythm"
            | "Kayla's Reconstruction"
            | "Kozilek's Command" => cap.min(24),
            _ => return None,
        }
    } else if c.description == "Choose how much {E} to pay" {
        match name {
            "Wrath of the Skies" => sweep(g, c.player, true, c.max).unwrap_or(0),
            "Galvanic Discharge" => c.max,
            _ => return None,
        }
    } else {
        return None;
    };
    Some(value.clamp(c.min, c.max))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finishers::tests::{compile, land};
    use ironsmith::{Subtype, Zone};
    #[test]
    fn repeated_x_pays_for_each_copy_after_fixed_costs() {
        assert_eq!(budget(5, 0, 2, u32::MAX), 2);
        assert_eq!(budget(5, 2, 1, u32::MAX), 3);
        assert_eq!(budget(5, 2, 1, 1), 1);
        assert_eq!(budget(1, 2, 1, u32::MAX), 0);
    }
    #[test]
    fn no_authored_limit_still_uses_available_mana() {
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let p = g.turn.active_player;
        let a = Agent::new([Seat::Teacher; 2], 19, false);
        let spell = compile(
            "Stonecoil Serpent",
            "Mana cost: {X}\nType: Artifact Creature — Snake\nPower/Toughness: 0/0\nThis creature enters with X +1/+1 counters on it.",
        );
        let id = g.create_object_from_definition(&spell, p, Zone::Stack);
        for _ in 0..4 {
            g.create_object_from_definition(&land("Forest", Subtype::Forest), p, Zone::Battlefield);
        }
        assert_eq!(
            number(&a, &g, &NumberContext::x_value(p, id, u32::MAX)),
            Some(4)
        );
        assert_eq!(number(&a, &g, &NumberContext::x_value(p, id, 2)), Some(2));
        assert_eq!(
            number(&a, &g, &NumberContext::x_value_with_min(p, id, 5, 10)),
            None
        );
    }
    #[test]
    fn sweeper_spares_our_large_threat_and_counts_existing_energy() {
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let actor = Agent::new([Seat::Teacher; 2], 19, false);
        let creature = |n| {
            crate::curriculum::creature("Unit", (n, n))
                .mana_cost(crate::curriculum::mana(n as u32))
                .build()
        };
        g.create_object_from_definition(&creature(6), p, Zone::Battlefield);
        g.create_object_from_definition(&creature(3), q, Zone::Battlefield);
        assert_eq!(sweep(&g, p, true, 7), Some(3));
        assert_eq!(sweep(&g, p, true, 2), None);
        assert_eq!(sweep(&g, p, false, 0), None);
        let spell = compile(
            "Wrath of the Skies",
            "Mana cost: {X}{W}{W}\nType: Sorcery\nDraw a card.",
        );
        let id = g.create_object_from_definition(&spell, p, Zone::Stack);
        for _ in 0..5 {
            g.create_object_from_definition(&land("Plains", Subtype::Plains), p, Zone::Battlefield);
        }
        g.players[p.index()].energy_counters = 1;
        assert_eq!(
            number(&actor, &g, &NumberContext::x_value(p, id, u32::MAX)),
            Some(2)
        );
        let energy = NumberContext::new(p, Some(id), 0, 8, "Choose how much {E} to pay");
        assert_eq!(number(&actor, &g, &energy), Some(3));
    }
}
