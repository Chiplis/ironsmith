// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

pub(super) fn check(data: &str, spells: &[&str], lands: bool) {
    let seats = [0, 1, 2, 3].map(PlayerId::from_index);
    let permanent = if lands {
        compile("Forest", "Type: Basic Land — Forest")
    } else {
        creature("Unit", (3, 3)).build()
    };
    let cards = spells
        .iter()
        .map(|s| compile("Pool", &format!("Mana cost: {{2}}\nType: Sorcery\n{s}")))
        .collect::<Vec<_>>();
    let mut errors = 0;
    for line in data.lines() {
        let f: Vec<i32> = line
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        let mut g = GameState::new(vec!["Seat".into(); if f[0] == 2 { 2 } else { 4 }], 20);
        if f[0] == 1 {
            g.enable_team_vs_team(vec![seats[..2].to_vec(), seats[2..].to_vec()])
                .unwrap();
        }
        let p = seats[f[1] as usize];
        g.turn.active_player = p;
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        g.turn.turn_number = 6;
        for (i, &q) in seats.iter().enumerate().take(g.players.len()) {
            g.players[i].life = if f[3] == 4 {
                20
            } else {
                5 + 5 * ((f[3] + i as i32) % 4)
            };
            if f[2] & (1 << i) != 0 {
                let id = g.create_object_from_definition(&permanent, q, Zone::Battlefield);
                if i % 2 == 0 {
                    g.tap(id);
                }
            }
        }
        let id = g.create_object_from_definition(&cards[f[4] as usize], p, Zone::Hand);
        let program = g.object(id).unwrap().spell_effect.as_deref().unwrap();
        let mut m = Memory::new(7);
        let (score, plan) = spell::program_score(&g, p, id, program, false, None, &mut m);
        let chosen = match plan.announcement.targets.as_deref() {
            Some([Target::Player(q)]) => q.index() as i32,
            None | Some([]) => -1,
            _ => -2,
        };
        let got = [i32::from(score > 0), chosen, m.roll(100) as i32];
        if got != f[5..] {
            if errors < 7 {
                eprintln!("{line} {got:?} {score} {:?}", plan.kind);
            }
            errors += 1;
        }
    }
    assert_eq!(data.lines().count(), 680 * spells.len());
    assert_eq!(errors, 0);
}

#[test]
fn java_mana_activation_and_drain() {
    check(
        include_str!("siphon.txt"),
        &[
            "Target player activates a mana ability of each land they control. Then that player loses all unspent mana and you add the mana lost this way.",
            "Target player loses all unspent mana.",
            "You lose all unspent mana.",
            "Each opponent loses all unspent mana.",
        ],
        true,
    )
}
