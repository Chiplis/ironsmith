// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::object::CounterType as K;

#[test]
fn java_proliferate_cost_and_recipients() {
    let unit = creature("Unit0", (4, 4)).mana_cost(mana(3)).build();
    let artifact = compile("Unit1", "Mana cost: {3}\nType: Artifact");
    let walker = compile("Unit2", "Mana cost: {3}\nType: Planeswalker\nLoyalty: 3");
    let forest = compile("Forest", "Type: Basic Land — Forest");
    let sources = (0..=4)
        .map(|n| compile("Device", &format!("Type: Artifact\n{{{n}}}: Proliferate.")))
        .collect::<Vec<_>>();
    let rows = include_str!("proliferate.txt").lines().collect::<Vec<_>>();
    assert_eq!(rows.len(), 1760);
    let mut errors = vec![];
    for cases in rows.chunks_exact(5) {
        let key: Vec<_> = cases[0].split_whitespace().collect();
        let profile = match key[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => unreachable!(),
        };
        let (mut board, p, q, _) = setup();
        board.turn.phase = Phase::NextMain;
        board.turn.turn_number = 7;
        let owner = if key[1] == "0" { p } else { q };
        let kind = key[2].parse::<usize>().unwrap();
        let target = (kind < 3).then(|| {
            board.create_object_from_definition(
                [&unit, &artifact, &walker][kind],
                owner,
                Zone::Battlefield,
            )
        });
        if kind == 2 {
            set_loyalty(&mut board, target.unwrap(), 0);
        }
        for name in key[3].split(',') {
            let (t, amount) = name.split_once(':').unwrap_or((name, "1"));
            let n = amount.parse::<u32>().unwrap();
            if let Some(id) = target {
                let counter = match t {
                    "P1P1" => K::PlusOnePlusOne,
                    "M1M1" => K::MinusOneMinusOne,
                    "STUN" => K::Stun,
                    "CHARGE" => K::Charge,
                    "AGE" => K::Age,
                    "DOOM" => K::Doom,
                    "FINALITY" => K::Finality,
                    "SHIELD" => K::Shield,
                    "LOYALTY" => K::Loyalty,
                    _ => panic!("{t}"),
                };
                board.add_counters(id, counter, n);
            } else {
                let who = &mut board.players[owner.index()];
                match t {
                    "POISON" => who.poison_counters = n,
                    "ENERGY" => who.energy_counters = n,
                    "EXPERIENCE" => who.experience_counters = n,
                    "RAD" => {
                        who.other_counters.insert(K::Rad, n);
                    }
                    _ => panic!("{t}"),
                }
            }
        }
        for _ in 0..4 {
            board.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        for &line in cases {
            let f: Vec<_> = line.split_whitespace().collect();
            assert_eq!(&f[..4], &key[..4]);
            let mut g = board.clone();
            let source = g.create_object_from_definition(
                &sources[f[4].parse::<usize>().unwrap()],
                p,
                Zone::Battlefield,
            );
            let mut ai = ForgeController::new(7);
            ai.set_seat(p, profile, &[]);
            let activate = LegalAction::ActivateAbility {
                source,
                ability_index: 0,
            };
            let ctx =
                PriorityContext::new(&g, p, vec![activate.clone(), LegalAction::PassPriority])
                    .unwrap();
            let use_it = ai.decide_priority(&g, &ctx) == activate;
            let prompt = ProliferateContext::new(
                p,
                Some(source),
                target.into_iter().map(|id| (id, String::new())).collect(),
                if target.is_none() {
                    vec![(owner, String::new())]
                } else {
                    vec![]
                },
            );
            let result = ai.decide_proliferate(&g, &prompt);
            let pick = !result.permanents.is_empty() || !result.players.is_empty();
            if use_it != (f[5] == "1") || pick != (f[6] == "1") {
                errors.push((line, use_it, pick))
            }
        }
    }
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(8)]
    );
}
