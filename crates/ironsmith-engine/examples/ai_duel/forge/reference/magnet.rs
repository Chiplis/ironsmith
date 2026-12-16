// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::game_state::StackEntry;

#[test]
fn java_spell_redirection() {
    let magnet = compile(
        "Magnet",
        "Mana cost: {2}\nType: Artifact Creature\nPower/Toughness: 0/4\n{U/P}: Change a target of target spell or ability to this creature.",
    );
    let spells = [
        "This spell deals 2 damage to any target.",
        "This spell deals 3 damage to any target.",
        "Target creature gets +3/+3 until end of turn.",
        "Destroy target creature.",
    ]
    .map(|text| {
        compile(
            "Effect",
            &format!("Mana cost: {{1}}\nType: Instant\n{text}"),
        )
    });
    let island = compile("Island", "Type: Basic Land — Island");
    let unit = creature("Other", (3, 3)).mana_cost(mana(3)).build();
    let seats = [0, 1, 2, 3].map(PlayerId::from_index);
    let mut count = 0;
    let mut errors = 0;
    for line in include_str!("magnet.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|s| s.parse::<usize>().unwrap())
            .collect();
        let mut g = GameState::new(vec!["Seat".into(); 4], 20);
        let p = seats[0];
        let q = seats[f[1]];
        if f[0] == 1 {
            g.enable_team_vs_team(vec![seats[..2].to_vec(), seats[2..].to_vec()])
                .unwrap();
        }
        g.turn.active_player = q;
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        let mut creatures: Vec<_> = seats
            .iter()
            .map(|&s| g.create_object_from_definition(&unit, s, Zone::Battlefield))
            .collect();
        let source = g.create_object_from_definition(&magnet, p, Zone::Battlefield);
        creatures.push(source);
        creatures.push(g.create_object_from_definition(&magnet, p, Zone::Battlefield));
        if f[4] != 0 {
            g.create_object_from_definition(&island, p, Zone::Battlefield);
        }
        let id = g.create_object_from_definition(&spells[f[2]], q, Zone::Stack);
        let target = if f[3] < 6 {
            Target::Object(creatures[f[3]])
        } else {
            Target::Player(seats[f[3] - 6])
        };
        g.stack
            .push(StackEntry::new(id, q).with_targets(vec![target]));
        let act = g
            .object(source)
            .unwrap()
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(act) => Some(act),
                _ => None,
            })
            .unwrap();
        let (score, plan) = spell::program_score(
            &g,
            p,
            source,
            &act.effects,
            false,
            Some(act),
            &mut Memory::new(7),
        );
        assert_eq!(g.stack[0].targets, [target]);
        let answer = score > 0 && plan.announcement.targets == Some(vec![Target::Object(id)]);
        if answer != (f[5] != 0) || (score > 0) != answer {
            if errors < 4 {
                eprintln!(
                    "{line} score={score} targets={:?} kind={:?}",
                    plan.announcement.targets, plan.kind
                );
            }
            errors += 1;
        }
        count += 1;
    }
    assert_eq!(count, 512);
    assert_eq!(errors, 0);
}
