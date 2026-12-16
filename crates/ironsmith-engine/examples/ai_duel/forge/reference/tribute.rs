// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_sacrifice_preference_across_turns() {
    let rider = compile(
        "Rider",
        "Mana cost: {1}{W}{W}\nType: Creature — Human Soldier\nPower/Toughness: 1/2\nTraining\nWhenever Rider trains, exile up to one other target creature from the battlefield or creature card from a graveyard.\nWhen Rider leaves the battlefield, put the exiled cards onto the battlefield under their owners' control.",
    );
    let costs = [0, 1, 2].map(|n| compile("Relic", &format!("Mana cost: {{{n}}}\nType: Artifact")));
    let mut errors = vec![];
    let mut count = 0;
    for block in include_str!("tribute.txt")
        .lines()
        .collect::<Vec<_>>()
        .chunks_exact(18)
    {
        let f: Vec<_> = block[0].split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        let mut m = Memory::new(7);
        m.profile = match f[0] {
            "Default" => Profile::Default,
            "Experimental" => Profile::Experimental,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            _ => panic!(),
        };
        let id = g.create_object_from_definition(&rider, p, Zone::Battlefield);
        let own = f[1].parse::<i32>().unwrap();
        let other = f[2].parse::<i32>().unwrap();
        let unit = |n| creature("Scout", (n, n)).mana_cost(mana(3)).build();
        if other > 0 {
            let ex = g.create_object_from_definition(&unit(other), q, Zone::Exile);
            g.add_exiled_with_source_link(id, ex);
        }
        if own > 0 {
            let card = g.create_object_from_definition(&unit(own), p, Zone::Graveyard);
            let mut req = TargetRequirementContext::single("", vec![Target::Object(card)]);
            req.min_targets = 0;
            let ctx = TargetsContext::new(p, id, "", vec![req]);
            assert_eq!(targets(&g, &ctx, &mut m), Some(vec![Target::Object(card)]));
        }
        m.next_turn();
        assert_eq!(m.sacrifice.contains(&id), f[4] == "1", "{}", block[0]);
        for &line in block {
            count += 1;
            let mut state = g.clone();
            let f: Vec<_> = line.split_whitespace().collect();
            let mut board = vec![id];
            for kind in f[3].bytes() {
                let card = if kind.is_ascii_digit() {
                    let n = i32::from(kind - b'0');
                    let def = creature("Token", (n, n)).mana_cost(mana(n as _)).build();
                    state.create_object_from_definition(&def, p, Zone::Battlefield)
                } else {
                    state.create_object_from_definition(
                        &costs[usize::from(kind - b'A')],
                        p,
                        Zone::Battlefield,
                    )
                };
                board.push(card);
            }
            let menu = SelectObjectsContext::new(
                p,
                None,
                "Choose two permanents to sacrifice",
                board
                    .iter()
                    .map(|&id| SelectableObject::new(id, state.object(id).unwrap().name.as_str()))
                    .collect(),
                2,
                Some(2),
            );
            let selected = objects(&state, &menu, &mut m)
                .unwrap()
                .iter()
                .map(|id| board.iter().position(|b| b == id).unwrap())
                .collect::<Vec<_>>();
            if selected != [f[5].parse::<usize>().unwrap(), f[6].parse().unwrap()] {
                errors.push((line, selected));
            }
        }
    }
    assert_eq!(count, 3024);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}
