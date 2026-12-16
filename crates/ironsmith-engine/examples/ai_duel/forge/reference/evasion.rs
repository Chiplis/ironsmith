// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_projected_flying() {
    let card = compile(
        "Wings",
        "Mana cost: {1}\nType: Sorcery\nTarget creature gains flying until end of turn.",
    );
    let mut errors = [0; 2];
    let mut count = 0;
    for line in include_str!("evasion.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<u64>().unwrap();
        let (mut g, p, q, _) = setup();
        let mut memory = Memory::new(n(4));
        memory.profile = java_profile(f[0]);
        let unit = |power| creature("Probe", (power, power)).mana_cost(mana(3)).build();
        g.turn.active_player = p;
        g.turn.phase = Phase::FirstMain;
        g.turn.turn_number = 5;
        g.turn.step = None;
        g.players[q.index()].life = n(3) as i32;
        if n(3) < 20 {
            g.turn_store.turn_history.record_event(
                &ironsmith::triggers::TriggerEvent::new(
                    ironsmith::events::LifeLossEvent::new(q, 20 - n(3) as u32, false),
                    Default::default(),
                ),
                None,
                None,
            );
        }
        for (owner, power) in [(p, n(1)), (q, n(2))] {
            if power > 0 {
                let id =
                    g.create_object_from_definition(&unit(power as i32), owner, Zone::Battlefield);
                g.remove_summoning_sickness(id);
            }
        }
        let id = g.create_object_from_definition(&card, p, Zone::Hand);
        let (score, _) = spell::cast(
            &g,
            p,
            id,
            g.object(id).unwrap(),
            &ironsmith::CastingMethod::Normal,
            &mut memory,
        );
        let roll = memory.percent_roll();
        for (i, wrong) in [(score > 0) != (n(5) > 0), roll != n(6)]
            .into_iter()
            .enumerate()
        {
            if wrong {
                if errors[i] < 10 {
                    eprintln!("{line} got {score} {roll}");
                }
                errors[i] += 1;
            }
        }
        count += 1;
    }
    assert_eq!(count, 1120);
    assert_eq!(errors, [0; 2]);
}
