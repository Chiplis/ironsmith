// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_target_and_discard_count() {
    let forest = compile("Forest", "Type: Basic Land — Forest");
    let spells = [
        "Target opponent discards X cards.",
        "Target opponent discards two cards.",
        "Target player discards X cards.",
        "Target player discards two cards.",
        "Each opponent discards X cards.",
        "Each opponent discards two cards.",
    ]
    .map(|line| {
        compile(
            "Loss",
            &format!(
                "Mana cost: {}\nType: Sorcery\n{line}",
                if line.contains(" X ") {
                    "{X}{1}"
                } else {
                    "{2}"
                }
            ),
        )
    });
    let mut rows = 0;
    let mut errors = [[0; 2]; 6];
    let mut base = setup().0;
    for line in include_str!("discard.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|s| s.parse::<i32>().unwrap())
            .collect();
        let p = PlayerId::from_index(0);
        let k = f[5] as usize;
        if k == 0 {
            base = GameState::new((0..f[0]).map(|n| format!("P{n}")).collect(), 20);
            base.turn.turn_number = 6;
            base.turn.active_player = p;
            base.turn.phase = if f[1] == 1 {
                Phase::FirstMain
            } else {
                Phase::NextMain
            };
            base.turn.step = None;
            base.players.last_mut().unwrap().life = 10;
            for _ in 0..f[2] {
                base.create_object_from_definition(&forest, p, Zone::Battlefield);
            }
            if f[3] > 0 {
                for _ in 0..f[4] {
                    base.create_object_from_definition(
                        &forest,
                        PlayerId::from_index(f[3] as u8),
                        Zone::Hand,
                    );
                }
            }
        }
        let mut g = base.clone();
        let mut m = Memory::new(7);
        let id = g.create_object_from_definition(&spells[k], p, Zone::Hand);
        let (score, plan) = spell::cast(
            &g,
            p,
            id,
            g.object(id).unwrap(),
            &ironsmith::CastingMethod::Normal,
            &mut m,
        );
        let target = plan
            .announcement
            .targets
            .as_ref()
            .and_then(|v| v.first())
            .map_or(-1, |t| match t {
                Target::Player(q) => q.index() as i32,
                _ => -2,
            });
        let got = if score > 0 {
            (1, target, plan.pay_x.unwrap_or(0) as i32)
        } else {
            (0, -1, 0)
        };
        let next = m.percent_roll() as i32;
        for (i, miss) in [got != (f[6], f[7], f[8]), next != f[9]]
            .into_iter()
            .enumerate()
        {
            if miss {
                if errors[k][i] < 2 {
                    eprintln!("{line} {got:?} {next}");
                }
                errors[k][i] += 1;
            }
        }
        rows += 1;
    }
    assert_eq!(rows, 1296);
    assert_eq!(errors, [[0; 2]; 6]);
}
