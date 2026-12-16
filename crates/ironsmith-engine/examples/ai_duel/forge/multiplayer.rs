// SPDX-License-Identifier: GPL-3.0-or-later
//! Adapted from AiAttackController.choosePreferredDefenderPlayer.
//! Forge enumerates opponents in turn order starting after the actor.
use super::*;

pub(super) fn opponents(g: &GameState, p: PlayerId) -> impl Iterator<Item = &ironsmith::Player> {
    let order = &g.turn_store.turn_order;
    let start = order.iter().position(|&id| id == p).map_or(0, |i| i + 1);
    order[start..]
        .iter()
        .chain(&order[..start])
        .filter_map(move |&id| g.player(id))
        .filter(move |op| op.is_in_game() && g.are_opponents(p, op.id))
}

pub(super) fn weakest(g: &GameState, p: PlayerId) -> &ironsmith::Player {
    // During game-end cleanup the actor may be the only player remaining.
    opponents(g, p)
        .min_by_key(|o| o.life)
        .unwrap_or(&g.players[p.index()])
}

pub(super) fn preferred(
    g: &GameState,
    p: PlayerId,
    combat: bool,
    memory: &mut Memory,
) -> Option<PlayerId> {
    let lowest = opponents(g, p).min_by_key(|o| o.life)?;
    if lowest.life <= 8 {
        return Some(lowest.id);
    }
    let mut choices: Vec<_> = opponents(g, p).map(|o| o.id).collect();
    if combat {
        for opponent in opponents(g, p) {
            if g.monarch() == Some(opponent.id) && g.can_become_monarch(p) {
                choices.push(opponent.id);
            }
            if g.initiative() == Some(opponent.id) {
                choices.push(opponent.id);
            }
        }
    }
    if choices.len() == 1 {
        return choices.first().copied();
    }
    Some(choices[memory.roll(choices.len() as u64) as usize])
}

#[test]
fn java_preferred_defender() {
    let mut cases = 0;
    for line in include_str!("reference/multiplayer.txt").lines() {
        let mut fields = line.split_whitespace().map(|x| x.parse::<usize>().unwrap());
        let [n, seat, life, monarch, initiative, combat, seed, expected] =
            std::array::from_fn(|_| fields.next().unwrap());
        let mut g = GameState::new((0..n).map(|i| format!("P{i}")).collect(), 20);
        g.players[(seat + 1) % n].life = life as i32;
        g.set_monarch(Some(PlayerId::from_index(monarch as u8)))
            .unwrap();
        g.set_initiative(Some(PlayerId::from_index(initiative as u8)));
        let mut memory = Memory::new(seed as u64);
        let choice = preferred(
            &g,
            PlayerId::from_index(seat as u8),
            combat == 1,
            &mut memory,
        );
        assert_eq!(choice, Some(PlayerId::from_index(expected as u8)), "{line}");
        cases += 1;
    }
    assert_eq!(cases, 210);
}
