// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::object::CounterType as C;

#[test]
fn java_move_counter() {
    let cards = (0..6)
        .map(|i| {
            let kind = if i % 2 == 0 { "+1/+1" } else { "-1/-1" };
            let text = if i < 4 {
                let ends = if i < 2 {
                    "this creature onto target creature"
                } else {
                    "target creature onto this creature"
                };
                format!("Mana cost: {{2}}\nType: Creature\nPower/Toughness: 2/4\n{{2}}: Move a {kind} counter from {ends}.")
            } else {
                format!("Mana cost: {{2}}\nType: Instant\nMove a {kind} counter from target creature onto another target creature.")
            };
            compile("Transfer Probe", &text)
        })
        .collect::<Vec<_>>();
    let units = super::fight_tests::fighters();
    let mut diffs = vec![];
    let mut missed = [0; 6];
    let mut n = 0;
    let mut board = None;
    for row in include_str!("move.txt").lines() {
        n += 1;
        let f = row.split_whitespace().collect::<Vec<_>>();
        let parse = |i: usize| f[i].parse::<usize>().unwrap();
        let mode = parse(0);
        let activated = mode < 4;
        if (n - 1) % 12 == 0 {
            let (mut g, p, q, _) = setup();
            g.turn.turn_number = 7;
            let source = g.create_object_from_definition(
                &cards[mode],
                p,
                if activated {
                    Zone::Battlefield
                } else {
                    Zone::Hand
                },
            );
            let mut all = vec![source];
            for (seat, group) in [(p, f[1]), (q, f[2])] {
                for key in group.bytes().filter(|&k| k != b'-') {
                    all.push(g.create_object_from_definition(
                        &units[(key - b'1') as usize],
                        seat,
                        Zone::Battlefield,
                    ));
                }
            }
            let counter = if mode % 2 == 0 {
                C::PlusOnePlusOne
            } else {
                C::MinusOneMinusOne
            };
            for (i, &id) in all.iter().enumerate() {
                if parse(3) & (1 << i) != 0 {
                    g.add_counters(id, counter, 1);
                }
            }
            let action = if activated {
                let ability_index = g
                    .object(source)
                    .unwrap()
                    .abilities
                    .iter()
                    .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
                    .unwrap();
                LegalAction::ActivateAbility {
                    source,
                    ability_index,
                }
            } else {
                cast(source)
            };
            board = Some((g, p, q, all, action));
        }
        let (g, p, q, all, action) = board.as_mut().unwrap();
        g.turn.active_player = if parse(5) == 0 { *p } else { *q };
        (g.turn.phase, g.turn.step) = match parse(4) {
            0 => (Phase::FirstMain, None),
            1 => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        let mut ai = ForgeController::new(parse(6) as _);
        let c =
            PriorityContext::new(g, *p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let mut got = -1;
        if ai.decide_priority(g, &c) == *action {
            let legal = all
                .iter()
                .skip(usize::from(!activated))
                .rev()
                .copied()
                .map(Target::Object)
                .collect();
            let ctx = TargetsContext::new(
                *p,
                all[0],
                "",
                vec![TargetRequirementContext::single("", legal)],
            );
            let answer = ai.decide_targets(g, &ctx);
            got = all
                .iter()
                .position(|&id| answer.as_slice() == [Target::Object(id)])
                .map_or(-2, |i| i as i32);
        }
        if got != f[7].parse::<i32>().unwrap() {
            if missed[mode] < 5 {
                diffs.push(format!("{row} got {got}"));
            }
            missed[mode] += 1;
        }
    }
    assert_eq!(n, 10368);
    assert_eq!(missed, [0; 6], "{diffs:?}");
}
