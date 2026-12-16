// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_rearrange_timing_and_targets() {
    let defs = [
        "your library",
        "target player's library",
        "target opponent's library",
    ]
    .map(|library| {
        let text =
            format!("Look at the top three cards of {library}, then put them back in any order.");
        [
            compile(
                "Inspect",
                &format!("Mana cost: {{1}}\nType: Sorcery\n{text}"),
            ),
            compile(
                "Device",
                &format!("Mana cost: {{1}}\nType: Artifact\n{{1}}: {text}"),
            ),
            compile(
                "Device",
                &format!("Mana cost: {{1}}\nType: Artifact\n{{T}}: {text}"),
            ),
            compile(
                "Device",
                &format!("Mana cost: {{1}}\nType: Artifact\n{{0}}: {text}"),
            ),
            compile(
                "Device",
                &format!(
                    "Mana cost: {{1}}\nType: Artifact\n{{1}}: {text} Activate only as a sorcery."
                ),
            ),
        ]
    });
    let mut errors = vec![];
    let mut cases = 0;
    for lines in include_str!("portent.txt")
        .lines()
        .collect::<Vec<_>>()
        .chunks_exact(4)
    {
        let mut f = lines[0]
            .split_whitespace()
            .map(|s| s.parse::<usize>().unwrap());
        let [size, active, end, weak, kind, target] = std::array::from_fn(|_| f.next().unwrap());
        let mut g = GameState::new((0..size).map(|i| format!("P{i}")).collect(), 20);
        let p = PlayerId::from_index(0);
        g.turn.active_player = PlayerId::from_index(active as u8);
        g.turn.turn_number = 6;
        (g.turn.phase, g.turn.step) = if end == 1 {
            (Phase::Ending, Some(Step::End))
        } else {
            (Phase::NextMain, None)
        };
        g.players[weak].life = 5;
        let source = g.create_object_from_definition(
            &defs[target][kind],
            p,
            if kind == 0 {
                Zone::Hand
            } else {
                Zone::Battlefield
            },
        );
        let o = g.object(source).unwrap();
        let act = o.abilities.iter().find_map(|a| {
            if let AbilityKind::Activated(act) = &a.kind {
                Some(act)
            } else {
                None
            }
        });
        let program = if let Some(a) = act {
            &a.effects
        } else {
            o.spell_effect.as_ref().unwrap()
        };
        for &line in lines {
            let mut fields = line.split_whitespace().skip(6);
            let mut m = Memory::new(fields.next().unwrap().parse().unwrap());
            let expected = fields.next().unwrap().parse::<i32>().unwrap();
            let (score, plan) = spell::program_score(&g, p, source, program, false, act, &mut m);
            assert!(plan.reorder_top, "{line}");
            let actual = if score == 0 {
                -2
            } else if let Some(who) = plan.announcement.targets.as_ref() {
                let [Target::Player(q)] = who.as_slice() else {
                    panic!("{line}")
                };
                q.index() as i32
            } else {
                -1
            };
            if actual != expected {
                errors.push((line, actual));
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 8400);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        errors.iter().take(12).collect::<Vec<_>>()
    );
}
