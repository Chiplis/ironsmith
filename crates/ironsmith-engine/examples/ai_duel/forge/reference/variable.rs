// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_variable_damage() {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let damage = compile(
        "Flame",
        "Mana cost: {X}{1}\nType: Sorcery\nFlame deals X damage to any target.",
    );
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("variable.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = match f[0] {
            "Default" => Profile::Default,
            "Reckless" => Profile::Reckless,
            "Cautious" => Profile::Cautious,
            "Experimental" => Profile::Experimental,
            _ => panic!("{line}"),
        };
        let (mut g, p, q, mut ai) = setup_profile(profile);
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = f[1].parse().unwrap();
        g.players[q.index()].life = f[3].parse().unwrap();
        for _ in 0..f[2].parse::<usize>().unwrap() {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        let mut legal = vec![Target::Player(p), Target::Player(q)];
        let size = f[4].parse().unwrap();
        if size != 0 {
            let enemy = creature("Enemy", (size, size)).mana_cost(mana(3)).build();
            let id = g.create_object_from_definition(&enemy, q, Zone::Battlefield);
            legal.push(Target::Object(id));
        }
        let id = g.create_object_from_definition(&damage, p, Zone::Hand);
        let menu = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let (target, x) = if ai.decide_priority(&g, &menu) == cast(id) {
            let mut prompt = NumberContext::new(p, Some(id), 0, 100, "");
            prompt.is_x_value = true;
            let x = ai.decide_number(&g, &prompt);
            let c =
                TargetsContext::new(p, id, "", vec![TargetRequirementContext::single("", legal)]);
            let target = match ai.decide_targets(&g, &c).as_slice() {
                [Target::Player(who)] if *who == q => "foe",
                [Target::Object(_)] => "creature",
                _ => "other",
            };
            (target, x)
        } else {
            ("pass", 0)
        };
        if f[5] != target || f[6].parse::<u32>().unwrap() != x {
            errors.push((line, target, x))
        }
        cases += 1;
    }
    assert_eq!(cases, 288);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}
