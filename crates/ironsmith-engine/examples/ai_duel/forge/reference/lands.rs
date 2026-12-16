// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_land_priority() {
    use ironsmith::Subtype::*;
    let lands = [Plains, Island, Swamp, Mountain, Forest]
        .into_iter()
        .zip(BASIC)
        .map(|(ty, name)| land(name, ty))
        .collect::<Vec<_>>();
    let spells = ['W', 'U', 'B', 'R', 'G'].map(|color| {
        compile(
            "Scout",
            &format!("Mana cost: {{{color}}}\nType: Creature — Scout\nPower/Toughness: 1/1"),
        )
    });
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("lands.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = match f[0] {
            "Default" => Profile::Default,
            "Reckless" => Profile::Reckless,
            "Cautious" => Profile::Cautious,
            "Experimental" => Profile::Experimental,
            _ => panic!("{line}"),
        };
        let (mut g, p, _, mut ai) = setup_profile(profile);
        let count: usize = f[1].parse().unwrap();
        let offset: usize = f[2].parse().unwrap();
        g.turn.turn_number = (count * 2 + 1) as _;
        g.turn.phase = if f[4] == "1" {
            Phase::FirstMain
        } else {
            Phase::NextMain
        };
        for j in 0..count {
            g.create_object_from_definition(&lands[j % 5], p, Zone::Battlefield);
        }
        let mut actions = vec![];
        for i in [4, 0, 3, 1, 2] {
            let land_id = g.create_object_from_definition(&lands[(i + offset) % 5], p, Zone::Hand);
            actions.push(LegalAction::PlayLand { land_id });
        }
        if let Ok(i) = f[3].parse::<usize>() {
            g.create_object_from_definition(&spells[i], p, Zone::Hand);
        }
        actions.push(LegalAction::PassPriority);
        let menu = PriorityContext::new(&g, p, actions).unwrap();
        let result = match ai.decide_priority(&g, &menu) {
            LegalAction::PlayLand { land_id } => g.object(land_id).unwrap().name.to_string(),
            _ => "pass".into(),
        };
        if result != f[5] {
            errors.push((line, result))
        }
        cases += 1;
    }
    assert_eq!(cases, 1200);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}
