//! Two-step policy improvement on matched shuffles. Each bit toggles
//! one eligible decision. All subsequent actions follow the base policy.
use crate::{defense::State, duel::Duel, horizon_lab::Puzzle, interaction::Lists, *};
use ironsmith::decision::GameResult;
use serde_json::{Value, json};
fn position(seed: u64, held: bool, reserve: bool, swift: &CardDefinition) -> Puzzle {
    let kind = seed as usize % 4;
    let seat = usize::from(!reserve && kind < 2);
    let q = seat ^ 1;
    let mut rng = Rng(seed.wrapping_mul(15331));
    let mut dice = |n: u64| (rng.next() % n) as i32;
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.players[seat].life = 2 + dice(10);
    game.players[q].life = 4 + dice(10);
    let mut decks = [vec![], vec![]];
    let land = CardDefinitionBuilder::new(CardId::new(), "Mountain")
        .card_types(vec![CardType::Land])
        .subtypes(vec![Subtype::Mountain])
        .build();
    let cost = |n| ManaCost::from_symbols(vec![ManaSymbol::Red]).add_generic(n);
    let body = |name, p, t| curriculum::creature(name, (p, t)).mana_cost(cost(0));
    let instant = |name: &str, n, e| {
        CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Instant])
            .mana_cost(cost(n))
            .with_spell_effect(vec![e])
            .build()
    };
    let burn = |n| {
        instant(
            &format!("Spark {n}"),
            0,
            Effect::deal_damage(n, ChooseSpec::AnyTarget),
        )
    };
    let remove = instant("Remove", 0, Effect::destroy(ChooseSpec::target_creature()));
    let swift = if held {
        swift.clone()
    } else {
        body("Pupil", 1 + dice(2), 1 + dice(2))
            .haste()
            .prowess()
            .build()
    };
    let runner = body("Charger", 2 + dice(3), 1 + dice(3)).haste().build();
    let finisher = body("Sprinter", 3 + dice(3), 2 + dice(2))
        .haste()
        .mana_cost(cost(1))
        .build();
    let wall = body("Guard", 1 + dice(4), 1 + dice(4)).build();
    let mut add = |i: usize, d: &CardDefinition, z: Zone| {
        let id = game.create_object_from_definition(d, PlayerId::from_index(i as u8), z);
        if z == Zone::Battlefield {
            game.remove_summoning_sickness(id)
        }
        decks[i].push(d.clone());
    };
    for i in 0..2 {
        for _ in 0..4 {
            add(i, &land, Zone::Library)
        }
        // Mix hidden hands with the unseen library. Identical public deck counts
        // can correspond to immediate burn, another threat, or a land.
        let mut pile = vec![
            land.clone(),
            land.clone(),
            runner.clone(),
            burn(2),
            burn(3),
            if i == q { swift.clone() } else { wall.clone() },
            finisher.clone(),
        ];
        for _ in 0..if i == q { 1 + dice(2) } else { dice(2) } {
            let j = dice(pile.len() as u64) as usize;
            add(i, &pile.swap_remove(j), Zone::Hand)
        }
        while !pile.is_empty() {
            let j = dice(pile.len() as u64) as usize;
            add(i, &pile.swap_remove(j), Zone::Library)
        }
        for _ in 0..if i == q {
            2 + dice(2)
        } else if reserve {
            2
        } else if kind == 2 {
            1
        } else {
            1 + dice(2)
        } {
            add(i, &land, Zone::Battlefield)
        }
    }
    add(
        q,
        if kind == 0 || kind == 3 {
            &swift
        } else {
            &runner
        },
        Zone::Battlefield,
    );
    if dice(3) == 0 {
        add(q, &runner, Zone::Battlefield)
    }
    if dice(2) == 0 {
        add(seat, &wall, Zone::Battlefield)
    }
    if kind == 3 {
        add(q, &finisher, Zone::Hand)
    }
    if reserve {
        add(seat, &wall, Zone::Hand);
        add(
            seat,
            &instant(
                "Intercept",
                1,
                Effect::deal_damage(3, ChooseSpec::target_creature()),
            ),
            Zone::Hand,
        );
        if dice(2) == 0 {
            add(
                q,
                &instant(
                    "Boost",
                    0,
                    Effect::pump(
                        3,
                        3,
                        ChooseSpec::target_creature(),
                        ironsmith_core::Until::EndOfTurn,
                    ),
                ),
                Zone::Hand,
            );
        }
    } else {
        if kind >= 2 || dice(2) == 0 {
            add(seat, &wall, Zone::Hand)
        }
        if kind == 1 || dice(3) == 0 {
            add(seat, &remove, Zone::Hand)
        } else {
            add(seat, &burn(2 + dice(2)), Zone::Hand)
        }
        if dice(3) == 0 {
            add(seat, &burn(2), Zone::Hand)
        }
    }
    let lists = Lists::new([&decks[0], &decks[1]]);
    Puzzle {
        game,
        decks,
        lists,
        seat,
        kind,
    }
}
fn play(
    l: &Puzzle,
    m: &Model,
    rival: &Model,
    bits: Option<u8>,
    limit: Option<usize>,
) -> Result<Value, String> {
    let mut seats = [Seat::Network(rival); 2];
    seats[l.seat] = Seat::Network(m);
    let mut a = Agent::new(seats, 0, false);
    a.lists = l.lists.clone();
    a.spells = true;
    a.prompts.trace = true;
    a.planner.load([&l.decks[0], &l.decks[1]]);
    if let Some(mask) = bits {
        a.defense = Some(State::teacher(l.seat, mask))
    }
    if let Some(s) = a.defense.as_mut() {
        s.limit = limit
    }
    let mut d = Duel::new(l.game.clone());
    while d.game.turn.turn_number - l.game.turn.turn_number < 64 {
        if let Some(result) = d.step(&mut a, true)? {
            let win = match result {
                GameResult::Winner(p) => {
                    if p.index() == l.seat {
                        1.
                    } else {
                        0.
                    }
                }
                GameResult::Draw => 0.5,
                _ => return Err("partial defense result".into()),
            };
            let ev = &a.events[l.seat];
            let changes = [
                "def_wait",
                "def_respond",
                "def_reserve",
                "def_follow",
                "def_keep",
            ]
            .map(|k| ev.get(k).copied().unwrap_or(0));
            return Ok(
                json!({"branch":bits,"win":win,"turn":d.game.turn.turn_number,"decisions":a.defense.map(|s|s.log).unwrap_or_default(),"changes":changes}),
            );
        }
    }
    Err("unfinished defense game".into())
}
fn tree(l: &Puzzle, m: &Model, rival: &Model) -> Result<Vec<Value>, String> {
    let mut rows = vec![play(l, m, rival, Some(0), None)?];
    if !rows[0]["decisions"].as_array().unwrap().is_empty() {
        for bits in 1..4 {
            rows.push(play(l, m, rival, Some(bits), None)?)
        }
    }
    Ok(rows)
}
pub fn run(args: &[String]) -> Result<(), String> {
    let [mode, model, rival, first, count] = args else {
        return Err("defense (teach|probe|test|first|two) model opponent first count".into());
    };
    let m = Model::load(model)?;
    let other = Model::load(rival)?;
    let reserve = mode.starts_with("mana-");
    let mode = mode.strip_prefix("mana-").unwrap_or(mode);
    let teach = matches!(mode, "teach" | "probe");
    if !(teach || matches!(mode, "test" | "first" | "two"))
        || (teach
            && (m.defense.is_some()
                || m.horizon.is_some()
                || m.academy.is_some()
                || m.unified.is_some()))
    {
        return Err("invalid defense mode or teacher".into());
    }
    let limit = match mode {
        "first" => Some(1),
        "two" => Some(2),
        _ => None,
    };
    let swift = academy_lab::swift()?;
    let start = first.parse::<u64>().map_err(|e| e.to_string())?;
    let n = count.parse::<u64>().map_err(|e| e.to_string())?;
    for seed in start..start.checked_add(n).ok_or("seed range")? {
        let l = position(seed, mode != "teach", reserve, &swift);
        let lines = if teach {
            tree(&l, &m, &other)?
        } else {
            vec![play(&l, &m, &other, None, limit)?]
        };
        println!(
            "{}",
            json!({"seed":seed,"seat":l.seat,"kind":l.kind,"lines":lines})
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_keeps_the_unforced_result_and_same_prefix() {
        let m = crate::finishers::tests::test_model("sequences", "lines-v1");
        let swift = academy_lab::swift().unwrap();
        let mut branches = 0;
        let mut follow = 0;
        for seed in 0..16 {
            let l = position(seed, true, seed >= 8, &swift);
            let plain = play(&l, &m, &m, None, None).unwrap();
            let paths = tree(&l, &m, &m).unwrap();
            for k in ["turn", "win"] {
                assert_eq!(plain[k], paths[0][k])
            }
            if paths.len() == 4 {
                branches += 1;
                for (mask, line) in paths.iter().enumerate() {
                    let log = line["decisions"].as_array().unwrap();
                    assert_eq!(log[0]["x"], paths[0]["decisions"][0]["x"]);
                    for (j, d) in log.iter().enumerate() {
                        assert_eq!(d["flip"], mask & (1 << j) != 0);
                        assert_eq!(d["x"].as_array().unwrap().len(), crate::defense::N);
                        if j == 1 {
                            follow += 1;
                            assert_eq!(d["x"], paths[mask & 1]["decisions"][j]["x"]);
                        }
                    }
                }
            }
        }
        assert!(branches > 0 && follow > 0);
    }
}
