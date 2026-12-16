// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    ChooseSpec, Effect,
    effects::{BecomeSaddledUntilEotEffect, ClearSuspectedEffect, SolveCaseEffect, SuspectEffect},
    resolution::ResolutionProgram,
};

#[test]
fn java_status_and_skip_decisions() {
    let spells = [
        "Suspect target creature.",
        "Target player skips their next combat phase.",
    ]
    .map(|s| {
        compile(
            "Attribute",
            &format!("Mana cost: {{1}}\nType: Sorcery\n{s}"),
        )
    });
    let defs: Vec<_> = (0..30)
        .map(|n| {
            let pt = n % 6 + 1;
            let c = creature("Unit", (pt, pt)).mana_cost(mana(3));
            match n / 6 {
                1 => c.flying(),
                2 => c.menace(),
                3 => c.vigilance(),
                4 => c.defender(),
                _ => c,
            }
            .build()
        })
        .collect();
    let states = [
        Effect::new(BecomeSaddledUntilEotEffect::new()),
        Effect::new(SolveCaseEffect::new()),
        Effect::new(SuspectEffect::new(ChooseSpec::Source)),
        Effect::new(ClearSuspectedEffect::new(ChooseSpec::Source)),
    ]
    .map(|e| ResolutionProgram::from_effects(vec![e]));
    let seats = [0, 1, 2, 3].map(PlayerId::from_index);
    let mut cases = [0; 2];
    let mut errors = [0; 3];
    for line in include_str!("attribute.txt").lines() {
        let mut words = line.split_whitespace();
        let kind = words.next().unwrap();
        let f: Vec<_> = words.map(|s| s.parse::<i32>().unwrap()).collect();
        if kind == "self" {
            let (mut g, p, q, _) = setup_profile(Profile::Default);
            let bits = f[0];
            if bits & 1 != 0 {
                g.turn.phase = Phase::NextMain;
            }
            if bits & 2 != 0 {
                g.turn.active_player = q;
            }
            let source = g.create_object_from_definition(
                &defs[if bits & 4 != 0 { 26 } else { 2 }],
                p,
                Zone::Battlefield,
            );
            if bits & 8 != 0 {
                g.tap(source);
            }
            if bits & 16 != 0 {
                g.set_summoning_sick(source);
            } else {
                g.remove_summoning_sickness(source);
            }
            if bits & 32 != 0 {
                g.set_saddled_until_end_of_turn(source);
            }
            if bits & 64 != 0 {
                g.solve_case(source);
            }
            for (i, program) in states.iter().enumerate() {
                let (score, _) =
                    spell::program_score(&g, p, source, program, false, None, &mut Memory::new(7));
                assert_eq!(score > 0, f[1 + i] != 0, "{line} {i}");
            }
            cases[0] += 1;
            continue;
        }
        let mut g = GameState::new(vec!["Player".into(); 4], 20);
        let p = seats[f[1] as usize];
        if f[2] == 1 {
            g.enable_team_vs_team(vec![seats[..2].to_vec(), seats[2..].to_vec()])
                .unwrap();
        }
        g.turn.phase = Phase::FirstMain;
        g.turn.active_player = p;
        g.turn.step = None;
        g.players[f[3] as usize].life = f[4];
        let creatures: Vec<_> = f[8..]
            .iter()
            .map(|&code| {
                g.create_object_from_definition(
                    &defs[code as usize % 30],
                    seats[code as usize / 30],
                    Zone::Battlefield,
                )
            })
            .collect();
        let mut got = [-1; 3];
        for (which, spell) in spells.iter().enumerate() {
            let id = g.create_object_from_definition(spell, p, Zone::Hand);
            let mut m = Memory::new((f[0] + 7) as u64);
            let (score, plan) = spell::cast(
                &g,
                p,
                id,
                g.object(id).unwrap(),
                &ironsmith::CastingMethod::Normal,
                &mut m,
            );
            got[which] = match plan.announcement.targets.as_deref() {
                Some([Target::Object(x)]) => {
                    creatures.iter().position(|id| id == x).unwrap() as i32
                }
                Some([Target::Player(q)]) => q.index() as i32,
                _ if score == 0 => -1,
                _ => -2,
            };
            if which == 1 {
                got[2] = m.roll(100) as i32;
            }
        }
        for i in 0..3 {
            if got[i] != f[5 + i] {
                if errors[i] < 3 {
                    eprintln!("{line} {got:?}");
                }
                errors[i] += 1;
            }
        }
        cases[1] += 1;
    }
    assert_eq!(cases, [128, 576]);
    assert_eq!(errors, [0; 3]);
}
