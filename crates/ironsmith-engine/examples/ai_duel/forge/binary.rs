// SPDX-License-Identifier: GPL-3.0-or-later
//! AiController.chooseDirection, chooseEvenOdd and ChooseDirectionAi.
//! Infer the reason for the choice from the compiled effect and static rules.
use super::*;
use ironsmith::effects::{ChooseNamedOptionEffect, DirectionalAdjacentPlayerControlEffect};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Binary {
    Direction,
    Creature,
    Nonlands,
    Parity,
    Hand,
    Power,
}

fn pair(values: &[String], a: &str, b: &str) -> bool {
    values.len() == 2
        && [a, b]
            .iter()
            .all(|key| values.iter().any(|s| s.eq_ignore_ascii_case(key)))
}

pub(super) fn inspect(e: &ironsmith::Effect, choice: &mut Option<Binary>) {
    if let Some(named) = e.downcast_ref::<ChooseNamedOptionEffect>() {
        if pair(&named.options, "left", "right") {
            *choice = Some(Binary::Direction);
        }
        if pair(&named.options, "odd", "even") {
            *choice = Some(Binary::Parity);
        }
    }
    if let Some(gain) = e.downcast_ref::<DirectionalAdjacentPlayerControlEffect>()
        && gain.fixed_direction.is_none()
    {
        if gain.all_matching {
            *choice = Some(Binary::Nonlands);
        } else if gain.filter.card_types.contains(&CardType::Creature) {
            *choice = Some(Binary::Creature);
        }
    }
}

fn enters(o: &Object) -> Option<Binary> {
    for ability in o.abilities.iter() {
        let AbilityKind::Static(rule) = &ability.kind else {
            continue;
        };
        let Some(named) = rule.named_option_choice_as_enters() else {
            continue;
        };
        if named.at_random || named.each_player {
            continue;
        }
        if pair(&named.options, "odd", "even") {
            return Some(if o.has_static_ability_id(Key::Protection) {
                Binary::Power
            } else {
                Binary::Hand
            });
        }
        if pair(&named.options, "left", "right") {
            return Some(Binary::Direction);
        }
    }
    None
}

fn neighbors(g: &GameState, p: PlayerId) -> Option<[PlayerId; 2]> {
    let seats = g
        .physical_seats()
        .iter()
        .copied()
        .filter(|&q| g.player(q).is_some_and(|v| v.is_in_game()))
        .collect::<Vec<_>>();
    let i = seats.iter().position(|&q| q == p)?;
    let n = seats.len();
    (n >= 2).then(|| [seats[(i + 1) % n], seats[(i + n - 1) % n]])
}

fn field(g: &GameState, p: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
    g.battlefield
        .iter()
        .copied()
        .filter(move |&id| g.current_controller(id) == Some(p) && !g.is_phased_out(id))
}

fn nonlands(g: &GameState, p: PlayerId, source: ObjectId) -> i64 {
    field(g, p)
        .filter(|&id| {
            id != source
                && !g.is_face_down(id)
                && !g.calculated_card_types(id).contains(&CardType::Land)
        })
        .filter_map(|id| g.object(id))
        .map(|o| i64::from(mana_value(o)))
        .sum()
}

impl Binary {
    pub fn willing(self, g: &GameState, p: PlayerId, source: ObjectId) -> bool {
        // A forced resolution still makes a selection even when the
        // corresponding spell has no voluntary play logic in Forge.
        if self != Self::Nonlands {
            return false;
        }
        let Some([left, right]) = neighbors(g, p) else {
            return false;
        };
        let mine = nonlands(g, p, source);
        mine <= nonlands(g, left, source) && mine <= nonlands(g, right, source)
    }

    fn first(self, g: &GameState, p: PlayerId, id: ObjectId, m: &mut Memory) -> bool {
        match self {
            Self::Nonlands | Self::Creature => {
                if let Some([left, right]) = neighbors(g, p)
                    && left != right
                {
                    if self == Self::Nonlands {
                        return nonlands(g, left, id) > nonlands(g, right, id);
                    }
                    let best = |q| {
                        field(g, q)
                            .filter(|&i| g.calculated_card_types(i).contains(&CardType::Creature))
                            .map(|i| permanent(g, i))
                            .max()
                    };
                    let (a, b) = (best(left), best(right));
                    if a.is_some() || b.is_some() {
                        return a >= b;
                    }
                }
            }
            Self::Power | Self::Hand => {
                let mut difference = 0_i64;
                let mut add = |id: ObjectId, power: i32| {
                    let cost = if g.is_face_down(id) {
                        0
                    } else {
                        g.object(id).map_or(0, mana_value)
                    };
                    difference += if cost % 2 == 1 {
                        i64::from(power)
                    } else {
                        -i64::from(power)
                    };
                };
                if self == Self::Hand {
                    for &id in &g.players[p.index()].hand {
                        add(id, 1)
                    }
                } else {
                    for op in opponents(g, p) {
                        for id in field(g, op.id) {
                            add(id, g.calculated_power(id).unwrap_or_default());
                        }
                    }
                }
                return difference > 0;
            }
            _ => {}
        }
        m.bits(1) != 0
    }
}

pub(super) fn option(
    g: &GameState,
    c: &SelectOptionsContext,
    m: &mut Memory,
    plan: &Plan,
) -> Option<usize> {
    if c.options.len() != 2 || c.min != 1 || c.max != 1 {
        return None;
    }
    let id = c.source?;
    let kind = plan.binary.or_else(|| enters(g.object(id)?))?;
    let labels = match kind {
        Binary::Direction | Binary::Creature | Binary::Nonlands => ["left", "right"],
        _ => ["odd", "even"],
    };
    let [Some(a), Some(b)] = labels.map(|label| {
        c.options
            .iter()
            .find(|o| o.description.eq_ignore_ascii_case(label))
    }) else {
        return None;
    };
    match (a.legal, b.legal) {
        (true, true) => Some(if kind.first(g, c.player, id, m) {
            a.index
        } else {
            b.index
        }),
        (true, false) => Some(a.index),
        (false, true) => Some(b.index),
        _ => None,
    }
}
