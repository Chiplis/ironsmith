// SPDX-License-Identifier: GPL-3.0-or-later
//! PlayerControllerAi.sideboard.
use super::*;
use ironsmith::cards::CardDefinition;

// Forge iterates the plan's HashMap before rolling for each swap. IronSmith
// cards have oracle identity, so use Forge's default unknown printing
// (edition ???, no collector number, first art, nonfoil, no inventory flags).
fn bucket(name: &str, capacity: usize) -> usize {
    let hash = ["???", "N.A."].map(kinds::string_hash);
    let flags = 31 * 31 + 1237; // Objects.hash(null, false)
    let code = [kinds::string_hash(name), hash[0], hash[1], 1, 1237, flags]
        .into_iter()
        .fold(1u32, |a, b| a.wrapping_mul(31).wrapping_add(b));
    (code ^ (code >> 16)) as usize & (capacity - 1)
}

fn candidate(main: &CardDefinition, side: &CardDefinition, shared_type: bool) -> bool {
    let (a, b) = (&main.card, &side.card);
    if a.is_land() || a.name == b.name {
        return false;
    }
    if shared_type {
        if !a.card_types.iter().any(|t| b.card_types.contains(t)) {
            return false;
        }
    } else if a.is_creature() != b.is_creature() {
        return false;
    }
    a.mana_value() == b.mana_value()
        && a.colors().contains_all(b.colors())
        && !main.abilities.iter().any(|a| a.is_mana_ability())
}

// Exchange the original objects rather than creating replacement copies.
// A disabled match simply omits this optional step between games.
pub(super) fn apply(
    memory: &mut Memory,
    main: &mut Vec<CardDefinition>,
    side: &mut Vec<CardDefinition>,
    won: bool,
    limited: bool,
    hints: &[(&str, &str)],
) -> bool {
    let settings = memory.profile.settings();
    if limited || side.is_empty() || won && memory.percent_roll() > settings.sideboard_after_win {
        return false;
    }
    let mut plan = Vec::<(String, String)>::new();
    for &(out, into) in hints {
        let (out, into) = (out.trim(), into.trim());
        if main.iter().any(|c| c.card.name == out) && side.iter().any(|c| c.card.name == into) {
            if let Some(pair) = plan.iter_mut().find(|(k, _)| k == out) {
                pair.1 = into.to_owned()
            } else {
                plan.push((out.to_owned(), into.to_owned()))
            }
        }
    }
    let explicit = !plan.is_empty();
    if !explicit {
        let mut processed = std::collections::HashSet::new();
        for card in side.iter() {
            if card.card.is_land() || processed.contains(&card.card.name) {
                continue;
            }
            if let Some(replace) = main.iter().find(|c| {
                !processed.contains(&c.card.name)
                    && candidate(c, card, settings.sideboard_shared_type)
            }) {
                processed.insert(&replace.card.name);
                processed.insert(&card.card.name);
                plan.push((replace.card.name.clone(), card.card.name.clone()));
            }
        }
    }
    let mut capacity = 16;
    while plan.len() > capacity * 3 / 4 {
        capacity *= 2
    }
    plan.sort_by_key(|(out, _)| bucket(out, capacity));
    for (out, into) in plan {
        // The Java condition skips a pair when this roll is below the setting.
        if !explicit && memory.percent_roll() < settings.sideboard_skip {
            continue;
        }
        let count = main
            .iter()
            .filter(|c| c.card.name == out)
            .count()
            .min(side.iter().filter(|c| c.card.name == into).count());
        for _ in 0..count {
            let Some(i) = main.iter().position(|c| c.card.name == out) else {
                break;
            };
            let Some(j) = side.iter().position(|c| c.card.name == into) else {
                break;
            };
            main.push(side.remove(j));
            side.push(main.remove(i));
        }
    }
    true
}
