// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_peek_and_reveal() {
    let poses = [
        "Look at the top card of your library.",
        "Look at the top five cards of target player's library.",
        "Look at the top card of target opponent's library.",
        "Reveal the top card of target opponent's library.",
        "Look at the top X cards of your library.",
        "Look at the top X cards of target player's library.",
    ];
    let spells = poses
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            let cost = if i >= 4 { "{X}{G}" } else { "{1}" };
            compile(
                "Glimpse",
                &format!("Mana cost: {cost}\nType: Instant\n{text}"),
            )
        })
        .collect::<Vec<_>>();
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut count = 0;
    let mut errors = [0; 6];
    for line in include_str!("glimpse.txt").lines() {
        let f: Vec<i32> = line
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        let size = f[0] as usize;
        let p = PlayerId::from_index(f[1] as u8);
        let mut g = GameState::new(vec!["Seat".into(); size], 20);
        g.turn.turn_number = 6;
        g.turn.active_player = if f[2] == 0 {
            p
        } else {
            PlayerId::from_index(((p.index() + 1) % size) as u8)
        };
        g.turn.phase = if f[2] == 2 {
            Phase::Ending
        } else {
            Phase::FirstMain
        };
        g.turn.step = (f[2] == 2).then_some(Step::End);
        for i in 0..size {
            if f[3] & (1 << i) != 0 {
                g.create_object_from_definition(
                    &forest,
                    PlayerId::from_index(i as u8),
                    Zone::Library,
                );
            }
        }
        if f[4] == 2 {
            g.players[0].life = 6;
        }
        for _ in 0..f[4] {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        let k = f[5] as usize;
        let id = g.create_object_from_definition(&spells[k], p, Zone::Hand);
        g.create_object_from_definition(&forest, p, Zone::Hand);
        let program = g.object(id).unwrap().spell_effect.as_deref().unwrap();
        let mut memory = Memory::new(7 + f[3] as u64);
        let (score, plan) = spell::program_score(&g, p, id, program, true, None, &mut memory);
        let target = match plan.announcement.targets.as_deref() {
            Some([Target::Player(target)]) => target.index() as i32,
            None | Some([]) => -1,
            _ => -2,
        };
        let x = plan.pay_x.filter(|_| score > 0).map_or(-1, |x| x as i32);
        let got = [i32::from(score > 0), target, x, memory.roll(100) as i32];
        if got != f[6..] {
            if errors[k] < 4 {
                eprintln!("{line} {got:?} {:?}", plan.kind);
            }
            errors[k] += 1;
        }
        count += 1;
    }
    assert_eq!(count, 2160);
    assert_eq!(errors, [0; 6]);
}
