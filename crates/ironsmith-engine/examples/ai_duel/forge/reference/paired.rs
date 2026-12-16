// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_independent_target_pairs() {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let destroy = compile(
        "Removal",
        "Mana cost: {1}\nType: Sorcery\nDestroy target creature you control. Destroy target creature an opponent controls.",
    );
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("paired.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        let mut ai = ForgeController::new(7);
        ai.set_simulation_seat(p, Profile::Default, &[]);
        g.turn.priority_player = Some(p);
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 5;
        g.create_object_from_definition(&forest, p, Zone::Battlefield);
        let mut legal = vec![];
        for (i, name) in ["Ally", "Enemy", "Second", "Friend"]
            .into_iter()
            .enumerate()
        {
            let n = f[i].parse().unwrap();
            if n > 0 {
                let card = creature(name, (n, n)).mana_cost(mana(1)).build();
                let id = g.create_object_from_definition(
                    &card,
                    if i == 0 || i == 3 { p } else { q },
                    Zone::Battlefield,
                );
                g.remove_summoning_sickness(id);
                legal.push(Target::Object(id));
            }
        }
        let id = g.create_object_from_definition(&destroy, p, Zone::Hand);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let answer = if ai.decide_priority(&g, &ctx) == cast(id) {
            let ally = TargetRequirementContext::single("", vec![legal[0], legal[3]]);
            let enemy = TargetRequirementContext::single("", vec![legal[1], legal[2]]);
            let prompt = TargetsContext::new(p, id, "", vec![ally, enemy]);
            ai.decide_targets(&g, &prompt)
                .iter()
                .map(|t| match *t {
                    Target::Object(x) => g.object(x).unwrap().name.as_str(),
                    _ => panic!("{line}"),
                })
                .collect::<Vec<_>>()
                .join(",")
        } else {
            "pass".to_owned()
        };
        if answer != f[4] {
            errors.push((line, answer))
        }
        cases += 1;
    }
    assert_eq!(cases, 36);
    assert!(
        errors.is_empty(),
        "{} mismatches starting with {:?}",
        errors.len(),
        errors.iter().take(8).collect::<Vec<_>>()
    );
}
