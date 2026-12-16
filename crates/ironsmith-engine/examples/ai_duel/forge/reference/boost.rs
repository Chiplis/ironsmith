// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_activated_combat_bonuses() {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut definitions = std::collections::HashMap::new();
    let mut errors = vec![];
    let mut count = 0;
    for line in include_str!("boost.txt").lines() {
        let v: Vec<_> = line
            .split_whitespace()
            .map(|s| s.parse::<usize>().unwrap())
            .collect();
        let def=definitions.entry([v[0],v[1],v[2]]).or_insert_with(||{
            let effect=["Unit gets +1/+1 until end of turn.","Unit gets +2/+0 until end of turn.",
                "Unit gets -1/+3 until end of turn.","Put two +1/+1 counters on Unit.","Put a +1/+1 counter on Unit."][v[0]];
            let cost=["{2}","{1}{G}","{R}","{T}"][v[1]];
            let timing=[""," Activate only as a sorcery."][v[2]];
            compile("Unit",&format!("Mana cost: {{3}}\nType: Creature\nPower/Toughness: 2/2\n{cost}: {effect}{timing}"))
        });
        let (mut g, p, _, _) = setup();
        g.turn.turn_number = 7;
        let id = g.create_object_from_definition(def, p, Zone::Battlefield);
        if v[3] == 1 {
            g.set_summoning_sick(id)
        } else {
            g.remove_summoning_sickness(id)
        }
        if v[3] == 2 {
            g.tap(id);
        }
        for _ in 0..v[4] {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        let a = combat::fighting_body(&g, id, true);
        let b = combat::fighting_body(&g, id, false);
        let got = [a.power - 2, a.life - 2, b.power - 2, b.life - 2];
        if got.map(|n| n as usize) != v[5..] {
            errors.push((line, got));
        }
        count += 1;
    }
    assert_eq!(count, 480);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}
