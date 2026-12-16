// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_repeat_at_end_step() {
    let artifact = compile(
        "Pursuit",
        "Mana cost: {4}\nType: Artifact\n{X}, {T}: Target opponent mills a card, then repeats this process until a creature card or X cards have been put into their graveyard this way, whichever comes first. If one or more creature cards were put into that graveyard this way, sacrifice this artifact and put one of them onto the battlefield under your control. X can't be 0.",
    );
    let forest = crate::finishers::tests::land("Forest", ironsmith::Subtype::Forest);
    let mut count = 0;
    let mut errors = [0; 3];
    for line in include_str!("pursuit.txt").lines() {
        count += 1;
        let row: Vec<_> = line
            .split_whitespace()
            .map(|s| s.parse::<i32>().unwrap())
            .collect();
        let [
            players,
            mana,
            turn,
            phase,
            extra,
            life,
            seed,
            x,
            target,
            rand,
        ] = row[..]
        else {
            panic!("{line}")
        };
        let mut g = GameState::new(vec!["Seat".to_string(); players as usize], 20);
        let p = PlayerId::from_index(0);
        g.turn.turn_number = 6;
        g.turn.active_player = PlayerId::from_index(turn as u8);
        g.turn.phase = if phase == 0 {
            Phase::NextMain
        } else {
            Phase::Ending
        };
        g.turn.step = (phase == 1).then_some(Step::End);
        if extra != 0 {
            g.turn_store
                .extra_turns
                .push(PlayerId::from_index((extra - 1) as u8));
        }
        g.players[1].life = life;
        for _ in 0..mana {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        let host = g.create_object_from_definition(&artifact, p, Zone::Battlefield);
        let act = g
            .object(host)
            .unwrap()
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a),
                _ => None,
            })
            .unwrap();
        let mut m = Memory::new(seed as u64);
        let (score, plan) =
            spell::program_score(&g, p, host, &act.effects, false, Some(act), &mut m);
        let aim = match plan.announcement.targets.as_deref() {
            Some([Target::Player(seat)]) if score > 0 => seat.index() as i32,
            _ => -1,
        };
        let got = [
            plan.pay_x.filter(|_| score > 0).map_or(-1, |n| n as i32),
            aim,
            m.roll(100) as i32,
        ];
        for (i, expected) in [x, target, rand].into_iter().enumerate() {
            if got[i] != expected {
                if errors[i] < 4 {
                    eprintln!("{line} got {got:?}");
                }
                errors[i] += 1;
            }
        }
    }
    assert_eq!(count, 768);
    assert_eq!(errors, [0; 3]);
}
